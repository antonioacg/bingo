//! bingo-server [ENDEREÇO] [PASTA WEB]   padrão: 0.0.0.0:8787 ../web
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let addr = args.next().unwrap_or("0.0.0.0:8787".into());
    let web = args.next().unwrap_or("../web".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("orquestrador em {}", listener.local_addr()?);
    // Não há nada a salvar: ao receber o aviso de desligar (Ctrl+C ou Kubernetes), sai na hora.
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        done = axum::serve(listener, bingo_server::app(web.into())) => done,
        _ = term.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}
