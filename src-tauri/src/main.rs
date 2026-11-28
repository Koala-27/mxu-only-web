#[tokio::main]
async fn main() {
    if let Err(error) = mxu_lib::run().await {
        eprintln!("MXU Web: {error}");
        std::process::exit(1);
    }
}
