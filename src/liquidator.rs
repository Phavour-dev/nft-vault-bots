use alloy::{
    primitives::{address, U256},
    providers::RootProvider,
    transports::http::Http,
    signers::local::PrivateKeySigner,
    sol,
};
use alloy::rpc::client::RpcClient;
use std::str::FromStr;
use tokio::time::{sleep, Duration};
use eyre::Result;

// ─── Contract ABIs ───

sol! {
    #[sol(rpc)]
    interface VaultFactory {
        function allVaults(uint256 index) external view returns (address);
        function getVaultCount() external view returns (uint256);
    }
}

sol! {
    #[sol(rpc)]
    interface LendingPool {
        function isLiquidatable(address vault) external view returns (bool);
        function loans(address vault) external view returns (uint256 amount, uint256 debtShares, uint256 startTime);
    }
}

sol! {
    #[sol(rpc)]
    interface DutchAuctionLiquidator {
        function liquidate(address vault) external;
        function auctions(address vault) external view returns (uint256 debt, uint256 startPrice, uint256 startTime, bool active);
    }
}

// ─── Config ───

const RPC_URL: &str = "http://localhost:8545";
const PRIVATE_KEY: &str = "0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80";
const VAULT_FACTORY_ADDRESS: &str = "0x5b73C5498c1E3b4dbA84de0F1833c4a029d90519";
const LENDING_POOL_ADDRESS: &str = "0x34A1D3fff3958843C43aD80F30b94c510645C316";
const LIQUIDATOR_ADDRESS: &str = "0xA8452Ec99ce0C64f20701dB7dD3abDb607c00496";
const POLL_INTERVAL_SECS: u64 = 30;

// ─── Liquidation Bot ───

pub async fn run_liquidation_bot() -> Result<()> {
    println!("🔍 Liquidation Bot starting...");
    println!("   VaultFactory: {}", VAULT_FACTORY_ADDRESS);
    println!("   LendingPool: {}", LENDING_POOL_ADDRESS);

    let signer = PrivateKeySigner::from_str(PRIVATE_KEY)?;
    let url: reqwest::Url = RPC_URL.parse()?;
    let transport = Http::<reqwest::Client>::new(url);
    let provider: RootProvider<Http<reqwest::Client>> = 
        RootProvider::new(RpcClient::new(transport, true));

    let factory = VaultFactory::new(
        address!("5b73C5498c1E3b4dbA84de0F1833c4a029d90519"),
        provider.clone(),
    );
    let pool = LendingPool::new(
        address!("34A1D3fff3958843C43aD80F30b94c510645C316"),
        provider.clone(),
    );

    loop {
        match check_and_liquidate(&factory, &pool, &signer, &provider).await {
            Ok(liquidated) => {
                if liquidated > 0 {
                    println!("🎯 Liquidated {} vaults this round", liquidated);
                }
            }
            Err(e) => eprintln!("❌ Error: {}", e),
        }

        println!("⏳ Sleeping for {}s...", POLL_INTERVAL_SECS);
        sleep(Duration::from_secs(POLL_INTERVAL_SECS)).await;
    }
}

async fn check_and_liquidate(
    factory: &VaultFactory::VaultFactoryInstance<Http<reqwest::Client>, RootProvider<Http<reqwest::Client>>>,
    pool: &LendingPool::LendingPoolInstance<Http<reqwest::Client>, RootProvider<Http<reqwest::Client>>>,
    signer: &PrivateKeySigner,
    provider: &RootProvider<Http<reqwest::Client>>,
) -> Result<u32> {
    let count_result = factory.getVaultCount().call().await;
    
    let count = match count_result {
        Ok(c) => c._0,
        Err(_) => {
            println!("📋 No vaults yet or error reading count");
            return Ok(0);
        }
    };
    
    let count_u64: u64 = count.try_into().unwrap_or(0);
    if count_u64 == 0 {
        return Ok(0);
    }
    
    println!("📋 Checking {} vaults...", count_u64);
    let mut liquidated = 0u32;

    for i in 0..count_u64 {
        let i_u256 = U256::from(i);
        let vault_result = factory.allVaults(i_u256).call().await;
        
        let vault_addr = match vault_result {
            Ok(v) => v._0,
            Err(_) => continue,
        };
        
        let loan_result = pool.loans(vault_addr).call().await;
        let loan = match loan_result {
            Ok(l) => l,
            Err(_) => continue,
        };
        
        if loan.amount > U256::ZERO {
            let liq_result = pool.isLiquidatable(vault_addr).call().await;
            let is_liquidatable = match liq_result {
                Ok(l) => l._0,
                Err(_) => continue,
            };
            
            if is_liquidatable {
                println!("🚨 Vault {} is liquidatable! Triggering liquidation...", vault_addr);
                
                match trigger_liquidation(vault_addr, signer, provider).await {
                    Ok(tx_hash) => {
                        println!("✅ Liquidated: {} tx: {}", vault_addr, tx_hash);
                        liquidated += 1;
                    }
                    Err(e) => eprintln!("❌ Failed to liquidate {}: {}", vault_addr, e),
                }
            }
        }
    }
    
    Ok(liquidated)
}

async fn trigger_liquidation(
    vault_addr: alloy::primitives::Address,
    signer: &PrivateKeySigner,
    provider: &RootProvider<Http<reqwest::Client>>,
) -> Result<String> {
    let liquidator = DutchAuctionLiquidator::new(
        address!("A8452Ec99ce0C64f20701dB7dD3abDb607c00496"),
        provider,
    );

    let tx = liquidator.liquidate(vault_addr)
        .from(signer.address())
        .send()
        .await?;

    Ok(tx.tx_hash().to_string())
}