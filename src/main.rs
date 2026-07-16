use alloy::{
    primitives::{address, U256},
    providers::RootProvider,
    transports::http::Http,
    signers::local::PrivateKeySigner,
    sol,
};
use alloy::rpc::client::RpcClient;
use reqwest::Client;
use std::str::FromStr;
use tokio::time::{sleep, Duration};
use eyre::Result;

mod liquidator;
mod indexer;

sol! {
    #[sol(rpc)]
    interface OracleAdapter {
        function setPrice(address collection, uint256 price) external;
    }
}

const ORACLE_ADDRESS: &str = "0x7FA9385bE102ac3EAc297483Dd6233D62b3e1496";
const RPC_URL: &str = "http://localhost:8545";
const PRIVATE_KEY: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
const COLLECTION_SLUG: &str = "boredapeyachtclub";
const ORACLE_POLL_SECS: u64 = 300;

#[tokio::main]
async fn main() -> Result<()> {
    println!("🤖 NFT Vault Bot starting...");
    println!("   Running: Oracle Bot + Liquidation Bot + Indexer");

    tokio::join!(
        run_oracle_bot(),
        liquidator::run_liquidation_bot(),
        indexer::run_indexer(),
    );

    Ok(())
}

async fn run_oracle_bot() -> Result<()> {
    println!("🦀 Oracle Bot starting...");
    println!("   Collection: {}", COLLECTION_SLUG);
    println!("   Oracle: {}", ORACLE_ADDRESS);

    let client = Client::new();

    loop {
        match fetch_floor_price(&client, COLLECTION_SLUG).await {
            Ok(price_eth) => {
                println!("📊 Floor price: {:.4} ETH", price_eth);
                
                let price_wei = U256::from((price_eth * 1e18) as u128);
                
                match submit_price(price_wei).await {
                    Ok(tx_hash) => println!("✅ Submitted tx: {}", tx_hash),
                    Err(e) => eprintln!("❌ Submit failed: {}", e),
                }
            }
            Err(e) => eprintln!("❌ Fetch failed: {}", e),
        }

        println!("⏳ Oracle sleeping for {}s...", ORACLE_POLL_SECS);
        sleep(Duration::from_secs(ORACLE_POLL_SECS)).await;
    }
}

async fn fetch_floor_price(client: &Client, slug: &str) -> Result<f64> {
    let url = format!("https://api.opensea.io/api/v2/collections/{}/stats", slug);
    
    let resp = client
        .get(&url)
        .header("User-Agent", "nft-oracle-bot/0.1")
        .header("Accept", "application/json")
        .send()
        .await?;

    let text = resp.text().await?;
    let parsed: serde_json::Value = serde_json::from_str(&text)?;
    let floor_price = parsed["total"]["floor_price"].as_f64().unwrap_or(0.0);
    
    Ok(floor_price)
}

async fn submit_price(price: U256) -> Result<String> {
    let signer = PrivateKeySigner::from_str(PRIVATE_KEY)?;
    let url: reqwest::Url = RPC_URL.parse()?;
    let transport = Http::<reqwest::Client>::new(url);
    let provider: RootProvider<Http<reqwest::Client>> = RootProvider::new(RpcClient::new(transport, true));
    
    let oracle = address!("7FA9385bE102ac3EAc297483Dd6233D62b3e1496");
    let collection = address!("0000000000000000000000000000000000000000");

    let contract = OracleAdapter::new(oracle, provider);
    let tx = contract.setPrice(collection, price)
        .from(signer.address())
        .send()
        .await?;
    
    Ok(tx.tx_hash().to_string())
}