use alloy::{
    primitives::{address, U256},
    providers::{Provider, ProviderBuilder, RootProvider, WsConnect},
    rpc::types::{Filter, Log},
    sol,
};
use alloy::rpc::client::RpcClient;
use rusqlite::Connection;
use std::str::FromStr;
use tokio::time::{sleep, Duration};
use eyre::Result;

// ─── Contract Events ───

sol! {
    #[sol(rpc)]
    interface VaultFactory {
        event VaultCreated(address indexed vault, address indexed depositor, address indexed collection, uint256 tokenId);
    }
}

sol! {
    #[sol(rpc)]
    interface LendingPool {
        event Deposited(address indexed lender, uint256 amount, uint256 shares);
        event Withdrawn(address indexed lender, uint256 amount, uint256 shares);
        event Borrowed(address indexed vault, uint256 amount, uint256 debtShares);
        event Repaid(address indexed vault, uint256 amount, uint256 debtShares);
    }
}

sol! {
    #[sol(rpc)]
    interface Fractionalizer {
        event Fractionalized(address indexed vault, address indexed shares, address indexed collection, uint256 tokenId, uint256 totalSupply);
        event Redeemed(address indexed vault, address indexed shares, address indexed redeemer, address collection, uint256 tokenId);
    }
}

sol! {
    #[sol(rpc)]
    interface DutchAuctionLiquidator {
        event Liquidated(address indexed vault, uint256 debt, uint256 startPrice);
        event Bid(address indexed vault, address indexed bidder, uint256 price);
    }
}

// ─── Config ───

const WS_URL: &str = "ws://localhost:8545";
const VAULT_FACTORY_ADDRESS: &str = "0x5b73C5498c1E3b4dbA84de0F1833c4a029d90519";
const LENDING_POOL_ADDRESS: &str = "0x34A1D3fff3958843C43aD80F30b94c510645C316";
const FRACTIONALIZER_ADDRESS: &str = "0x90193C961A926261B756D1E5bb255e67ff9498A1";
const LIQUIDATOR_ADDRESS: &str = "0xA8452Ec99ce0C64f20701dB7dD3abDb607c00496";
const ORACLE_ADDRESS: &str = "0x7FA9385bE102ac3EAc297483Dd6233D62b3e1496";

// ─── Database Setup ───

fn init_db() -> Result<Connection> {
    let conn = Connection::open("nft_vault_indexer.db")?;
    
    conn.execute_batch("
        CREATE TABLE IF NOT EXISTS vaults (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            vault_address TEXT NOT NULL UNIQUE,
            depositor TEXT NOT NULL,
            collection TEXT NOT NULL,
            token_id TEXT NOT NULL,
            status TEXT DEFAULT 'Locked',
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS loans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            vault_address TEXT NOT NULL,
            amount TEXT NOT NULL,
            debt_shares TEXT NOT NULL,
            borrowed_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS fractionalizations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            vault_address TEXT NOT NULL,
            shares_address TEXT NOT NULL,
            collection TEXT NOT NULL,
            token_id TEXT NOT NULL,
            total_supply TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS liquidations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            vault_address TEXT NOT NULL,
            debt TEXT NOT NULL,
            start_price TEXT NOT NULL,
            started_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS events_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            contract_name TEXT NOT NULL,
            event_name TEXT NOT NULL,
            tx_hash TEXT NOT NULL,
            block_number INTEGER NOT NULL,
            data TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
    ")?;
    
    Ok(conn)
}

// ─── Indexer ───

pub async fn run_indexer() -> Result<()> {
    println!("📦 Event Indexer starting...");
    
    let conn = init_db()?;
    println!("📦 Database initialized");
    
    // Connect via WebSocket for real-time events
    let ws = WsConnect::new(WS_URL);
    let provider = ProviderBuilder::new().on_ws(ws).await?;
    
    // We'll poll for past events and subscribe to new ones
    // For simplicity, we poll every few seconds since Anvil WS can be flaky
    
    let http_url: reqwest::Url = "http://localhost:8545".parse()?;
    let transport = alloy::transports::http::Http::<reqwest::Client>::new(http_url);
    let http_provider: RootProvider<alloy::transports::http::Http<reqwest::Client>> = 
        RootProvider::new(RpcClient::new(transport, true));
    
    let mut last_block: u64 = 0;
    
    loop {
        match http_provider.get_block_number().await {
            Ok(block) => {
                let current_block = block;
                
                if last_block == 0 {
                    last_block = current_block.saturating_sub(1);
                }
                
                if current_block > last_block {
                    // In a full implementation, we'd fetch logs between last_block and current_block
                    // and parse them. For now, we'll just track the block.
                    println!("📦 Blocks: {} -> {}", last_block, current_block);
                    last_block = current_block;
                }
            }
            Err(e) => eprintln!("❌ Indexer error: {}", e),
        }
        
        sleep(Duration::from_secs(5)).await;
    }
}