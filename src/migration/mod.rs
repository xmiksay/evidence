use sea_orm_migration::prelude::*;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261102_000001_init::Migration),
            Box::new(m20261102_000002_comments_attachments::Migration),
            Box::new(m20261103_000003_audit_backup::Migration),
        ]
    }
}

mod m20261102_000001_init {
    use sea_orm_migration::prelude::*;

    pub struct Migration;

    impl MigrationName for Migration {
        fn name(&self) -> &str {
            "m20261102_000001_init"
        }
    }

    #[async_trait::async_trait]
    impl MigrationTrait for Migration {
        async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            manager
                .get_connection()
                .execute_unprepared(include_str!("m20261102_000001_init.sql"))
                .await?;
            Ok(())
        }

        async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            manager
                .get_connection()
                .execute_unprepared(
                    "DROP TABLE IF EXISTS audit_log, device_tags, devices, device_type_templates, \
                     device_type_parents, device_types, label_templates, \
                     counter_values, counters, tags, customers, auth_flows, api_tokens, sessions, webauthn_credentials, \
                     recovery_codes, user_totp, user_identities, identity_providers, users, \
                     namespaces CASCADE",
                )
                .await?;
            Ok(())
        }
    }
}

mod m20261102_000002_comments_attachments {
    use sea_orm_migration::prelude::*;

    pub struct Migration;

    impl MigrationName for Migration {
        fn name(&self) -> &str {
            "m20261102_000002_comments_attachments"
        }
    }

    #[async_trait::async_trait]
    impl MigrationTrait for Migration {
        async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            manager
                .get_connection()
                .execute_unprepared(include_str!("m20261102_000002_comments_attachments.sql"))
                .await?;
            Ok(())
        }

        async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            // objects in S3 are left behind
            manager
                .get_connection()
                .execute_unprepared("DROP TABLE IF EXISTS attachments, comments CASCADE")
                .await?;
            Ok(())
        }
    }
}

mod m20261103_000003_audit_backup {
    use sea_orm_migration::prelude::*;

    pub struct Migration;

    impl MigrationName for Migration {
        fn name(&self) -> &str {
            "m20261103_000003_audit_backup"
        }
    }

    #[async_trait::async_trait]
    impl MigrationTrait for Migration {
        async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            manager
                .get_connection()
                .execute_unprepared(include_str!("m20261103_000003_audit_backup.sql"))
                .await?;
            Ok(())
        }

        async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
            manager
                .get_connection()
                .execute_unprepared(
                    "DELETE FROM audit_log WHERE action IN ('backup', 'restore'); \
                     ALTER TABLE audit_log DROP CONSTRAINT audit_log_action_check; \
                     ALTER TABLE audit_log ADD CONSTRAINT audit_log_action_check \
                     CHECK (action IN ('create', 'update', 'delete'))",
                )
                .await?;
            Ok(())
        }
    }
}
