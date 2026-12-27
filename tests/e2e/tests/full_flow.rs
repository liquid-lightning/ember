//! The whole user journey against a live ember deployment: onboarding,
//! funding, channels, a plain Lightning payment, and the three cross-asset
//! flows (asset paid in the same asset, asset paid in L-BTC through the
//! swap service, and the same with no channel to the swap service), plus a
//! live price change from ember reaching the nodes.
//!
//! Topology (C = cln-swap, the swap provider; arrows = who funded it):
//!
//!   dave --L-BTC--> alice --L-BTC--> C <--L-BTC-- bob
//!                   alice <--asset-- C --asset--> bob
//!
//! One test, not many: every step builds on the channels and balances of
//! the one before, and provisioning nodes is the slow part.

use anyhow::{ensure, Result};
use ember_e2e::{eventually, step, Env, User, LBTC};
use std::time::Duration;

const CHANNEL_WAIT: Duration = Duration::from_secs(180);
const GOSSIP_WAIT: Duration = Duration::from_secs(240);

#[tokio::test(flavor = "multi_thread")]
async fn full_flow_with_asset_payments_and_swaps() -> Result<()> {
    let env = Env::load()?;
    let carol = env.swap_node_id_bytes();
    let asset = env.asset.clone();

    // ------------------------------------------------------------------
    step("onboarding: register three users through ember");
    let (alice, bob, dave) = tokio::try_join!(
        User::register(&env, "alice"),
        User::register(&env, "bob"),
        User::register(&env, "dave"),
    )?;

    step("every new node is peer-connected to the swap service by default");
    for u in [&alice, &bob, &dave] {
        eventually(
            &format!("{} connected to the swap service", u.name),
            Duration::from_secs(90),
            || async { Ok(u.is_connected_to(&carol).await?.then_some(())) },
        )
        .await?;
    }

    // ------------------------------------------------------------------
    step("funding: faucet -> each node's on-chain wallet");
    alice.fund_onchain(&env, 5_000_000).await?;
    bob.fund_onchain(&env, 3_000_000).await?;
    dave.fund_onchain(&env, 3_000_000).await?;
    env.mine(1).await?;
    for (u, sat) in [(&alice, 5_000_000), (&bob, 3_000_000), (&dave, 3_000_000)] {
        eventually(
            &format!("{}'s funds to confirm", u.name),
            Duration::from_secs(90),
            || async { Ok((u.confirmed_onchain_sat().await? >= sat).then_some(())) },
        )
        .await?;
    }

    // ------------------------------------------------------------------
    step("channels: L-BTC to the swap service, dave behind alice, asset channels from the swap service");
    alice.fund_channel(&carol, 2_000_000, 0).await?;
    // Bob pushes half, so the swap service can also pay *to* Bob in L-BTC.
    bob.fund_channel(&carol, 1_000_000, 500_000_000).await?;
    dave.connect(&alice, &env).await?;
    dave.fund_channel(&alice.pubkey, 1_000_000, 0).await?;
    // The swap provider funds asset channels from its CLN wallet, and gets the
    // coins for it (L-BTC for the fees, too) from elementsd's "faucet" wallet.
    for (what, amount) in [(asset.as_str(), "2000000"), ("lbtc", "100000")] {
        env.swap_cli(&["assetchan-migrate", what, amount]).await?;
    }
    env.mine(1).await?;
    eventually(
        "the swap provider's asset and L-BTC to confirm",
        Duration::from_secs(90),
        || async {
            let funds = env.swap_cli(&["assetchan-funds", "false"]).await?;
            let held = |name: &str| funds["elements"][name].as_u64().unwrap_or(0);
            Ok((held(&asset) >= 2_000_000 && held("bitcoin") >= 100_000).then_some(()))
        },
    )
    .await?;
    for u in [&alice, &bob] {
        env.swap_cli(&["assetchan-open", &u.pubkey_hex(), "1000000", &asset])
            .await?;
    }
    env.mine(6).await?;
    for (u, n) in [(&alice, 3), (&bob, 2), (&dave, 1)] {
        eventually(
            &format!("{}'s {n} channel(s) to be normal", u.name),
            CHANNEL_WAIT,
            || async { Ok(u.channels_normal(n).await?.then_some(())) },
        )
        .await?;
    }

    step("gossip: payers learn the public L-BTC channels");
    env.mine(6).await?; // announcement depth
    let alice_carol = alice.lbtc_scid_to(&carol).await?;
    let bob_carol = bob.lbtc_scid_to(&carol).await?;
    for (u, scid) in [
        (&alice, &bob_carol),
        (&dave, &alice_carol),
        (&dave, &bob_carol),
    ] {
        eventually(
            &format!("{} to learn channel {scid}", u.name),
            GOSSIP_WAIT,
            || async { Ok(u.knows_channel(scid).await?.then_some(())) },
        )
        .await?;
    }

    // ------------------------------------------------------------------
    step("plain L-BTC payment: alice -> bob via the swap service");
    let bolt11 = bob.invoice("lbtc-plain", 100_000_000).await?;
    alice.xpay(&bolt11).await?;
    let (paid, received, _) = bob.invoice_state("lbtc-plain").await?;
    ensure!(
        paid && received == 100_000_000,
        "bob's L-BTC invoice: paid={paid} received={received}"
    );

    // ------------------------------------------------------------------
    step("ember lists the asset with its price, and the swap service");
    let listed = alice.assets().list_assets().await?;
    let tknb = listed
        .iter()
        .find(|a| a.id == asset)
        .ok_or_else(|| anyhow::anyhow!("ListAssets doesn't offer {asset}"))?;
    let price = tknb
        .price
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no price for {asset}"))?;
    ensure!(
        price.from_asset == LBTC && price.rate_ppm == 1_000_000,
        "price: {price:?}"
    );
    ensure!(
        listed.iter().any(|a| a.id == LBTC),
        "ListAssets doesn't offer lbtc"
    );
    let swap = alice.assets().swap_service().await?;
    ensure!(
        swap == Some((env.swap_node_id.clone(), env.swap_service_addr())),
        "GetSwapService: {swap:?}"
    );

    // ------------------------------------------------------------------
    step("seeding alice with asset: the swap service pays alice's asset invoice");
    let seed = alice
        .assets()
        .create_invoice(&asset, 300_000_000, "asset-seed", "seed")
        .await?;
    env.swap_cli(&["assetchan-pay", &seed.bolt11, &asset])
        .await?;
    eventually("alice's asset balance", Duration::from_secs(60), || async {
        Ok((alice.asset_balance_msat(&asset).await? == 300_000_000).then_some(()))
    })
    .await?;

    // ------------------------------------------------------------------
    step("flow 1: bob requests the asset, alice pays in the asset (no swap)");
    let bob_before = bob.asset_balance_msat(&asset).await?;
    let inv = bob
        .assets()
        .create_invoice(&asset, 100_000_000, "asset-direct", "asset paid in asset")
        .await?;
    let paid = alice
        .assets()
        .pay_invoice(&inv.wrapped, None, Some(asset.clone()), None)
        .await?;
    ensure!(
        paid.status == "complete",
        "alice's direct asset payment: {paid:?}"
    );
    expect_invoice_paid(&bob, "asset-direct", 100_000_000, &paid.payment_preimage).await?;
    expect_balance(&bob, &asset, bob_before + 100_000_000).await?;
    // 100_000_000 plus the swap service's forwarding fee, in the asset.
    eventually(
        "alice's asset balance to drop by the payment",
        Duration::from_secs(30),
        || async {
            let left = alice.asset_balance_msat(&asset).await?;
            Ok((left <= 200_000_000 && left >= 200_000_000 - 1_000_000).then_some(()))
        },
    )
    .await?;

    // ------------------------------------------------------------------
    step("flow 2: bob requests the asset, alice pays in L-BTC (swap)");
    swap_payment(&env, &alice, &bob, "swap-direct", 50_000_000).await?;

    // ------------------------------------------------------------------
    step("flow 3: dave (no channel to the swap service) pays bob's asset invoice in L-BTC");
    ensure!(
        !dave.channels().await?.iter().any(|c| c.peer_id == carol),
        "dave must not have a channel to the swap service for this flow"
    );
    swap_payment(&env, &dave, &bob, "swap-via-alice", 20_000_000).await?;

    // ------------------------------------------------------------------
    step("price change in ember reaches ListAssets and every node's quotes");
    env.set_price_pair(1_500_000, 1_000).await?;
    let result = async {
        let listed = alice.assets().list_assets().await?;
        let rate = listed
            .iter()
            .find(|a| a.id == asset)
            .and_then(|a| a.price.as_ref())
            .map(|p| p.rate_ppm);
        ensure!(
            rate == Some(1_500_000),
            "ListAssets price after change: {rate:?}"
        );

        let inv = bob
            .assets()
            .create_invoice(&asset, 10_000_000, "price-check", "price check")
            .await?;
        // Nodes poll ember every 30s (pricetiers-ember-refresh-secs).
        let quote = eventually(
            "dave's quote to use the new price",
            Duration::from_secs(90),
            || {
                let wrapped = inv.wrapped.clone();
                let assets = dave.assets();
                async move {
                    let q = assets.quote_invoice(wrapped).await?;
                    Ok((q.rate_ppm == 1_500_000).then_some(q))
                }
            },
        )
        .await?;
        ensure!(quote.fee_base_msat == 1_000, "quote fee: {quote:?}");
        Ok(())
    }
    .await;
    env.set_price_pair(1_000_000, 0).await?; // restore, even on failure
    result?;

    step("PASS");
    Ok(())
}

/// `payer` pays `payee`'s asset invoice in L-BTC: leg 1 to the swap
/// service, leg 2 the swap service paying `payee` in the asset, both legs
/// sharing one payment hash.
async fn swap_payment(env: &Env, payer: &User, payee: &User, label: &str, msat: u64) -> Result<()> {
    let asset = &env.asset;
    let payee_before = payee.asset_balance_msat(asset).await?;
    let payer_before = payer.asset_balance_msat(LBTC).await?;

    let inv = payee
        .assets()
        .create_invoice(asset, msat, label, "asset paid in L-BTC")
        .await?;
    let quote = payer.assets().quote_invoice(&inv.wrapped).await?;
    ensure!(
        quote.from_asset == LBTC,
        "quote should be in L-BTC: {quote:?}"
    );
    // The payer prices with the very table ember gave the swap service.
    ensure!(quote.rate_ppm == 1_000_000, "quote rate: {quote:?}");
    let medium = quote
        .tiers
        .iter()
        .find(|t| t.name == "medium")
        .ok_or_else(|| anyhow::anyhow!("no medium tier: {quote:?}"))?
        .from_amount_msat;
    println!(
        "{} quoted {medium} msat L-BTC for {msat} msat of the asset",
        payer.name
    );

    let paid = payer
        .assets()
        .pay_invoice(&inv.wrapped, None, Some(LBTC.to_string()), None)
        .await?;
    ensure!(
        paid.status == "complete",
        "{}'s swap payment: {paid:?}",
        payer.name
    );

    expect_invoice_paid(payee, label, msat, &paid.payment_preimage).await?;
    expect_balance(payee, asset, payee_before + msat).await?;

    // Spent what was quoted, plus at most the 1% leg-1 routing budget.
    let spent = eventually(
        &format!(
            "{}'s L-BTC balance to drop by the quoted amount",
            payer.name
        ),
        Duration::from_secs(30),
        || async {
            let spent = payer_before.saturating_sub(payer.asset_balance_msat(LBTC).await?);
            Ok((spent >= medium).then_some(spent))
        },
    )
    .await?;
    ensure!(
        spent <= medium + medium / 100,
        "{} spent {spent} msat L-BTC, quote was {medium}",
        payer.name
    );
    println!("{} spent {spent} msat L-BTC", payer.name);
    Ok(())
}

async fn expect_invoice_paid(payee: &User, label: &str, msat: u64, preimage: &str) -> Result<()> {
    let (paid, received, payee_preimage) = payee.invoice_state(label).await?;
    ensure!(paid, "{}'s invoice {label} isn't paid", payee.name);
    ensure!(
        received == msat,
        "{}'s invoice {label}: received {received}, want {msat}",
        payee.name
    );
    ensure!(
        payee_preimage == preimage,
        "preimage mismatch on {label}: payer got {preimage}, payee has {payee_preimage}"
    );
    Ok(())
}

async fn expect_balance(u: &User, asset: &str, want: u64) -> Result<()> {
    eventually(
        &format!("{}'s {asset} balance to reach {want}", u.name),
        Duration::from_secs(30),
        || async { Ok((u.asset_balance_msat(asset).await? == want).then_some(())) },
    )
    .await
}
