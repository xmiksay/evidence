//! Number series: pattern formatting and atomic counter allocation.
//!
//! A series has a pattern (e.g. `A{YYYY}{seq:03}`) and points to a counter. A counter can be
//! shared by several series (one global sequence: A001, B002, D003) or private to a series
//! (A001, A002 / B001, B002), and can restart from 1 every year and/or for every customer
//! (`{CUST}-{YYYY}-{seq:03}` → ACME-2026-001, BETA-2026-001).

use chrono::{Datelike, NaiveDate};
use sea_orm::{ConnectionTrait, DbBackend, EntityTrait, Statement};

use crate::entity::{counter, counter_value, customer, number_series};
use crate::error::{AppError, AppResult};

/// Reset dimensions of a counter.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reset {
    pub yearly: bool,
    pub per_customer: bool,
}

impl From<&counter::Model> for Reset {
    fn from(c: &counter::Model) -> Self {
        Self {
            yearly: c.reset_yearly,
            per_customer: c.reset_per_customer,
        }
    }
}

enum Token {
    Lit(String),
    Seq(usize),
    Year4,
    Year2,
    Month,
    Day,
    Customer,
}

fn parse(pattern: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '{' {
            lit.push(c);
            continue;
        }
        let mut name = String::new();
        loop {
            match chars.next() {
                Some('}') => break,
                Some(c) => name.push(c),
                None => return Err("neuzavřená složená závorka".into()),
            }
        }
        if !lit.is_empty() {
            out.push(Token::Lit(std::mem::take(&mut lit)));
        }
        out.push(match name.as_str() {
            "seq" => Token::Seq(0),
            "YYYY" => Token::Year4,
            "YY" => Token::Year2,
            "MM" => Token::Month,
            "DD" => Token::Day,
            "CUST" => Token::Customer,
            n => match n.strip_prefix("seq:").map(str::parse::<usize>) {
                Some(Ok(w)) if w <= 20 => Token::Seq(w),
                _ => return Err(format!("neznámý zástupný symbol {{{n}}}")),
            },
        });
    }
    if !lit.is_empty() {
        out.push(Token::Lit(lit));
    }
    Ok(out)
}

/// Validates a pattern against the reset mode of its counter.
pub fn validate_pattern(pattern: &str, reset: Reset) -> AppResult<()> {
    let tokens = parse(pattern).map_err(|e| AppError::field("pattern", e))?;
    if !tokens.iter().any(|t| matches!(t, Token::Seq(_))) {
        return Err(AppError::field("pattern", "vzor musí obsahovat {seq} nebo {seq:N}"));
    }
    if reset.yearly && !tokens.iter().any(|t| matches!(t, Token::Year4 | Token::Year2)) {
        return Err(AppError::field(
            "pattern",
            "čítač se ročně resetuje, vzor proto musí obsahovat {YYYY} nebo {YY}",
        ));
    }
    if reset.per_customer && !tokens.iter().any(|t| matches!(t, Token::Customer)) {
        return Err(AppError::field(
            "pattern",
            "čítač se resetuje podle zákazníka, vzor proto musí obsahovat {CUST}",
        ));
    }
    Ok(())
}

/// Whether numbers of this series need a customer.
pub fn requires_customer(pattern: &str, reset: Reset) -> bool {
    reset.per_customer || parse(pattern).is_ok_and(|t| t.iter().any(|t| matches!(t, Token::Customer)))
}

/// Formats a number; `{CUST}` stays as is when no customer code is given (previews).
pub fn format(pattern: &str, seq: i64, date: NaiveDate, customer: Option<&str>) -> AppResult<String> {
    let tokens = parse(pattern).map_err(|e| AppError::field("pattern", e))?;
    let mut s = String::new();
    for t in tokens {
        match t {
            Token::Lit(l) => s.push_str(&l),
            Token::Seq(w) => s.push_str(&format!("{seq:0w$}")),
            Token::Year4 => s.push_str(&format!("{:04}", date.year())),
            Token::Year2 => s.push_str(&format!("{:02}", date.year() % 100)),
            Token::Month => s.push_str(&format!("{:02}", date.month())),
            Token::Day => s.push_str(&format!("{:02}", date.day())),
            Token::Customer => s.push_str(customer.unwrap_or("{CUST}")),
        }
    }
    Ok(s)
}

/// Key of the counter value a number is taken from: (year or 0, customer id or 0).
pub fn period(reset: Reset, date: NaiveDate, customer_id: Option<i64>) -> (i32, i64) {
    (
        if reset.yearly { date.year() } else { 0 },
        if reset.per_customer {
            customer_id.unwrap_or(0)
        } else {
            0
        },
    )
}

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

async fn load<C: ConnectionTrait>(db: &C, series: &number_series::Model) -> AppResult<counter::Model> {
    counter::Entity::find_by_id(series.counter_id)
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("čítač"))
}

/// Allocates the next number. Must run inside the transaction that stores the device so a
/// rollback also returns the number; the row lock on `counter_values` serializes writers.
pub async fn allocate<C: ConnectionTrait>(
    db: &C,
    series: &number_series::Model,
    customer: Option<&customer::Model>,
) -> AppResult<String> {
    let counter = load(db, series).await?;
    let reset = Reset::from(&counter);
    if customer.is_none() && requires_customer(&series.pattern, reset) {
        return Err(AppError::field(
            "customer_id",
            format!("řada {} čísluje podle zákazníka, zákazník je povinný", series.code),
        ));
    }
    let date = today();
    let (year, customer_id) = period(reset, date, customer.map(|c| c.id));
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO counter_values (counter_id, year, customer_id, value) VALUES ($1, $2, $3, 1)
             ON CONFLICT (counter_id, year, customer_id) DO UPDATE SET value = counter_values.value + 1
             RETURNING value",
            [counter.id.into(), year.into(), customer_id.into()],
        ))
        .await?
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("counter upsert returned no row")))?;
    let seq: i64 = row.try_get("", "value")?;
    format(&series.pattern, seq, date, customer.map(|c| c.code.as_str()))
}

/// The number the next allocation would produce (does not consume it).
pub async fn preview<C: ConnectionTrait>(
    db: &C,
    series: &number_series::Model,
    customer: Option<&customer::Model>,
) -> AppResult<String> {
    let counter = load(db, series).await?;
    let date = today();
    let (year, customer_id) = period(Reset::from(&counter), date, customer.map(|c| c.id));
    let current = counter_value::Entity::find_by_id((counter.id, year, customer_id))
        .one(db)
        .await?
        .map_or(0, |v| v.value);
    format(&series.pattern, current + 1, date, customer.map(|c| c.code.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, 7).unwrap()
    }

    #[test]
    fn formats_patterns() {
        assert_eq!(format("A{seq:03}", 1, d(), None).unwrap(), "A001");
        assert_eq!(format("A{YYYY}{seq:03}", 4, d(), None).unwrap(), "A2026004");
        assert_eq!(format("{YY}{MM}{DD}-{seq}", 12, d(), None).unwrap(), "260307-12");
        assert_eq!(format("X{seq:2}", 1234, d(), None).unwrap(), "X1234");
        assert_eq!(
            format("{CUST}-{YYYY}-{seq:03}", 1, d(), Some("ACME")).unwrap(),
            "ACME-2026-001"
        );
        assert_eq!(format("{CUST}-{seq}", 1, d(), None).unwrap(), "{CUST}-1");
    }

    const NONE: Reset = Reset {
        yearly: false,
        per_customer: false,
    };
    const YEAR: Reset = Reset {
        yearly: true,
        per_customer: false,
    };
    const CUST: Reset = Reset {
        yearly: false,
        per_customer: true,
    };
    const BOTH: Reset = Reset {
        yearly: true,
        per_customer: true,
    };

    #[test]
    fn validates_patterns() {
        assert!(validate_pattern("A{seq:03}", NONE).is_ok());
        assert!(validate_pattern("A{seq:03}", YEAR).is_err());
        assert!(validate_pattern("A{YY}{seq}", YEAR).is_ok());
        assert!(validate_pattern("A{YYYY}", NONE).is_err());
        assert!(validate_pattern("A{foo}{seq}", NONE).is_err());
        assert!(validate_pattern("A{seq", NONE).is_err());
        assert!(validate_pattern("A{seq}", CUST).is_err());
        assert!(validate_pattern("{CUST}{seq}", CUST).is_ok());
        assert!(validate_pattern("{CUST}{seq}", BOTH).is_err());
        assert!(validate_pattern("{CUST}{YY}{seq}", BOTH).is_ok());
    }

    #[test]
    fn customer_requirement() {
        assert!(!requires_customer("A{seq}", NONE));
        assert!(requires_customer("{CUST}{seq}", NONE));
        assert!(requires_customer("{CUST}{seq}", CUST));
    }

    #[test]
    fn periods() {
        assert_eq!(period(NONE, d(), Some(7)), (0, 0));
        assert_eq!(period(YEAR, d(), Some(7)), (2026, 0));
        assert_eq!(period(CUST, d(), Some(7)), (0, 7));
        assert_eq!(period(BOTH, d(), Some(7)), (2026, 7));
    }
}
