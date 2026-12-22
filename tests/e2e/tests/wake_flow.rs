//! Paying a user whose node ember has stopped for being idle: the swap
//! service holds the HTLC, asks ember (ember.wake.v1.Wake) to start the
//! node, and forwards once it's back, all within 60 seconds.
//!
//! Topology (C = cln-swap):
//!
//!   erin --L-BTC--> C --L-BTC--> fred (stopped when paid)
//!
//! Needs a CLN image with cln-plugins' wakeup-plugin (cln-plugins'
//! CLN_PLUGINS_COMMIT in infra/images/cln/Dockerfile), and cln-swap's
//! certificates from `ember-cli gen-swap-certs` (infra/up.sh).
//!
//! One sequential test, like full_flow.rs: each step reuses the channels
//! of the one before, and provisioning nodes is the slow part.

use anyhow::{bail, ensure, Result};
use ember_e2e::{eventually, step, Env, User};
use std::time::{Duration, Instant};

const CHANNEL_WAIT: Duration = Duration::from_secs(180);
const GOSSIP_WAIT: Duration = Duration::from_secs(240);
/// The longest cln-swap holds an HTLC for a stopped node.
const MAX_HOLD: Duration = Duration::from_secs(60);
/// What a payment may take beyond the hold: routing, the payer's own work.
const SLACK: Duration = Duration::from_secs(15);

#[tokio::test(flavor = "multi_thread")]
async fn paying_a_stopped_node_wakes_it_within_sixty_seconds() -> Result<()> {
    let env = Env::load()?;
    let carol = env.swap_node_id_bytes();

    // ------------------------------------------------------------------
    step("setup: erin and fred, each with an L-BTC channel to the swap service");
    let (erin, fred) =
        tokio::try_join!(User::register(&env, "erin"), User::register(&env, "fred"))?;
    for u in [&erin, &fred] {
        eventually(
            &format!("{} connected to the swap service", u.name),
            Duration::from_secs(90),
            || async { Ok(u.is_connected_to(&carol).await?.then_some(())) },
        )
        .await?;
    }
    erin.fund_onchain(&env, 3_000_000).await?;
    fred.fund_onchain(&env, 2_000_000).await?;
    env.mine(1).await?;
    for (u, sat) in [(&erin, 3_000_000), (&fred, 2_000_000)] {
        eventually(
            &format!("{}'s funds", u.name),
            Duration::from_secs(90),
            || async { Ok((u.confirmed_onchain_sat().await? >= sat).then_some(())) },
        )
        .await?;
    }
    erin.fund_channel(&carol, 2_000_000, 0).await?;
    // Fred pushes half, so the swap service can pay him.
    fred.fund_channel(&carol, 1_000_000, 500_000_000).await?;
    env.mine(6).await?;
    for u in [&erin, &fred] {
        eventually(
            &format!("{}'s channel to be normal", u.name),
            CHANNEL_WAIT,
            || async { Ok(u.channels_normal(1).await?.then_some(())) },
        )
        .await?;
    }
    env.mine(6).await?;
    let fred_carol = fred.lbtc_scid_to(&carol).await?;
    eventually("erin to learn fred's channel", GOSSIP_WAIT, || async {
        Ok(erin.knows_channel(&fred_carol).await?.then_some(()))
    })
    .await?;

    // ------------------------------------------------------------------
    step("one payment to a stopped node succeeds within 60s");
    let invoices: Vec<String> = {
        let mut v = Vec::new();
        for i in 0..6 {
            v.push(fred.invoice(&format!("wake-{i}"), 10_000_000).await?);
        }
        v
    };
    stop_idle_nodes(&env, &fred).await?;
    wake_payer(&erin, &carol).await?;

    let started = Instant::now();
    erin.xpay(&invoices[0]).await?;
    let took = started.elapsed();
    println!("paid the stopped node in {took:?}");
    ensure!(took <= MAX_HOLD + SLACK, "payment took {took:?}");
    let (paid, received, _) = fred.invoice_state("wake-0").await?;
    ensure!(
        paid && received == 10_000_000,
        "fred's invoice: paid={paid} received={received}"
    );

    // ------------------------------------------------------------------
    step("five parallel payments to a stopped node: one scale-up, all paid");
    stop_idle_nodes(&env, &fred).await?;
    wake_payer(&erin, &carol).await?;
    let since = cluster_now(&env).await?;
    let started = Instant::now();
    let results = {
        let (a, b, c, d, e) = tokio::join!(
            erin.xpay(&invoices[1]),
            erin.xpay(&invoices[2]),
            erin.xpay(&invoices[3]),
            erin.xpay(&invoices[4]),
            erin.xpay(&invoices[5]),
        );
        [a, b, c, d, e]
    };
    let took = started.elapsed();
    for (i, r) in results.iter().enumerate() {
        ensure!(r.is_ok(), "parallel payment {i}: {:?}", r.as_ref().err());
    }
    ensure!(took <= MAX_HOLD + SLACK, "parallel payments took {took:?}");
    let logs = env
        .kubectl(&[
            "logs",
            "deploy/ember-server",
            &format!("--since-time={since}"),
        ])
        .await?;
    let wakes = logs
        .lines()
        .filter(|l| l.contains("waking stopped node") && l.contains(&fred.node_uuid))
        .count();
    ensure!(
        wakes == 1,
        "expected one scale-up of fred's node, saw {wakes}"
    );
    for i in 1..6 {
        let (paid, _, _) = fred.invoice_state(&format!("wake-{i}")).await?;
        ensure!(paid, "fred's invoice wake-{i} isn't paid");
    }

    // ------------------------------------------------------------------
    step("a node that can't start: the payment fails at about 60s instead of hanging");
    let bolt11 = fred.invoice("wake-broken", 10_000_000).await?;
    let sts = format!("statefulset/cln-{}", fred.node_uuid);
    env.kubectl(&["set", "image", &sts, "lightningd=ember/does-not-exist:none"])
        .await?;
    stop_idle_nodes(&env, &fred).await?;
    wake_payer(&erin, &carol).await?;
    let started = Instant::now();
    let result = tokio::time::timeout(MAX_HOLD + SLACK * 2, erin.xpay(&bolt11)).await;
    let took = started.elapsed();
    match result {
        Err(_) => bail!("payment to a node that can't start hung for {took:?}"),
        Ok(Ok(())) => bail!("payment to a node that can't start succeeded"),
        Ok(Err(e)) => println!("failed after {took:?} as expected: {e:#}"),
    }
    ensure!(
        took >= MAX_HOLD - Duration::from_secs(5),
        "failed after only {took:?}: was the HTLC held at all?"
    );

    env.ember_cli(&["set-idle-timeout", "900"]).await?;
    Ok(())
}

/// Lets ember's idle reaper stop every node, then waits until `user`'s
/// StatefulSet is at 0 replicas, and stops the reaper from stopping more.
/// Doesn't call `user`'s node: any proxied call would wake it.
async fn stop_idle_nodes(env: &Env, user: &User) -> Result<()> {
    env.ember_cli(&["set-idle-timeout", "1"]).await?;
    let sts = format!("statefulset/cln-{}", user.node_uuid);
    eventually(
        &format!("{}'s node to stop", user.name),
        Duration::from_secs(60),
        || async {
            let replicas = env
                .kubectl(&["get", &sts, "-o", "jsonpath={.spec.replicas}"])
                .await?;
            Ok((replicas.trim() == "0").then_some(()))
        },
    )
    .await?;
    env.ember_cli(&["set-idle-timeout", "900"]).await?;
    Ok(())
}

/// Wakes the payer through its own proxied call (as the app would) and
/// waits until it's reconnected to the swap service, so the timed payment
/// measures only the payee's wake.
async fn wake_payer(payer: &User, swap: &[u8]) -> Result<()> {
    eventually(
        &format!("{} back and connected", payer.name),
        Duration::from_secs(120),
        || async {
            Ok(
                (payer.is_connected_to(swap).await? && payer.channels_normal(1).await?)
                    .then_some(()),
            )
        },
    )
    .await
}

/// The cluster's current time, for `kubectl logs --since-time`.
async fn cluster_now(env: &Env) -> Result<String> {
    let out = env
        .kubectl(&[
            "exec",
            "deploy/postgres",
            "--",
            "date",
            "-u",
            "+%Y-%m-%dT%H:%M:%SZ",
        ])
        .await?;
    Ok(out.trim().to_string())
}
