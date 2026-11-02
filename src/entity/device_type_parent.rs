use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "device_type_parents")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub device_type_id: Uuid,
    #[sea_orm(primary_key, auto_increment = false)]
    pub parent_type_id: Uuid,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
