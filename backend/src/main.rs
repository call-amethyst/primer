use color_eyre::eyre::{Context, Result};
use primer::{app::build_app, db};

#[tokio::main]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let pool = db::connect().await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    primer::premier::start(&pool).map_err(color_eyre::eyre::Report::msg)?;
    let app = build_app(pool);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .wrap_err("Couldn't bind to Port 3000!")?;
    axum::serve(listener, app)
        .await
        .wrap_err("Couldn't start app!")?;
    Ok(())
}
