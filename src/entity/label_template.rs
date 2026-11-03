use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "label_templates")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: Uuid,
    pub namespace_id: Uuid,
    pub name: String,
    pub format: String,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    pub width_mm: Option<f64>,
    pub height_mm: Option<f64>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        if insert && self.id.is_not_set() {
            self.id = sea_orm::ActiveValue::Set(super::new_id());
        }
        Ok(self)
    }
}
