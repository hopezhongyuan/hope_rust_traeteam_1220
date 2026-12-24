use shop_infra::db::run_migrations;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let migration_database_url = std::env::var("MIGRATION_DATABASE_URL")
        .map_err(|_| "缺少 MIGRATION_DATABASE_URL（迁移专用账号，需 DDL 权限）")?;
    run_migrations(&migration_database_url).await?;
    println!("migrations applied");
    Ok(())
}
