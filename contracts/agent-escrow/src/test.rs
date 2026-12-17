use super::*;
use soroban_sdk::{testutils::{Address as _, Ledger as _}, token, Address, BytesN, Env, String};

struct Fixture {
    env: Env,
    client: Address,
    worker: Address,
    arbiter: Address,
    token: Address,
    escrow: AgentEscrowClient<'static>,
}

fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(admin.clone());
    let token = token_id.address();
    let client = Address::generate(&env);
    let worker = Address::generate(&env);
    let arbiter = Address::generate(&env);
    token::StellarAssetClient::new(&env, &token).mint(&client, &1_000);

    let escrow_id = env.register(AgentEscrow, ());
    let escrow = AgentEscrowClient::new(&env, &escrow_id);
    Fixture { env, client, worker, arbiter, token, escrow }
}

fn balance(f: &Fixture, who: &Address) -> i128 {
    token::Client::new(&f.env, &f.token).balance(who)
}

fn create(f: &Fixture, deadline: u64, window: u64) -> u64 {
    f.escrow.create_task(
        &f.client,
        &f.arbiter,
        &f.token,
        &400,
        &String::from_str(&f.env, "summarize 10 papers"),
        &deadline,
        &window,
    )
}

#[test]
fn happy_path_lock_claim_deliver_approve() {
    let f = setup();
    let id = create(&f, 2_000, 100);
    assert_eq!(balance(&f, &f.client), 600);

    f.escrow.claim(&f.worker, &id);
    f.escrow.deliver(&f.worker, &id, &BytesN::from_array(&f.env, &[7u8; 32]));
    f.escrow.approve(&f.client, &id);

    assert_eq!(balance(&f, &f.worker), 400);
    assert_eq!(f.escrow.get_task(&id).status, Status::Released);
}

#[test]
fn auto_release_after_silent_client() {
    let f = setup();
    let id = create(&f, 2_000, 100);
    f.escrow.claim(&f.worker, &id);
    f.escrow.deliver(&f.worker, &id, &BytesN::from_array(&f.env, &[1u8; 32]));

    // Too early: window still open.
    assert!(f.escrow.try_auto_release(&f.worker, &id).is_err());

    f.env.ledger().set_timestamp(1_101);
    f.escrow.auto_release(&f.worker, &id);
    assert_eq!(balance(&f, &f.worker), 400);
}

#[test]
fn refund_after_deadline_without_delivery() {
    let f = setup();
    let id = create(&f, 2_000, 100);
    f.escrow.claim(&f.worker, &id);

    assert!(f.escrow.try_refund(&id).is_err()); // deadline not reached
    f.env.ledger().set_timestamp(2_001);
    f.escrow.refund(&id);
    assert_eq!(balance(&f, &f.client), 1_000);
    assert_eq!(f.escrow.get_task(&id).status, Status::Refunded);
}

#[test]
fn dispute_resolved_by_arbiter_split() {
    let f = setup();
    let id = create(&f, 2_000, 100);
    f.escrow.claim(&f.worker, &id);
    f.escrow.deliver(&f.worker, &id, &BytesN::from_array(&f.env, &[3u8; 32]));
    f.escrow.dispute(&f.client, &id);

    // Non-arbiter cannot resolve; invalid split rejected.
    assert!(f.escrow.try_resolve(&f.client, &id, &5_000).is_err());
    assert!(f.escrow.try_resolve(&f.arbiter, &id, &10_001).is_err());

    f.escrow.resolve(&f.arbiter, &id, &2_500); // worker gets 25%
    assert_eq!(balance(&f, &f.worker), 100);
    assert_eq!(balance(&f, &f.client), 900);
    assert_eq!(f.escrow.get_task(&id).status, Status::Resolved);
}

#[test]
fn guards_reject_bad_calls() {
    let f = setup();
    let id = create(&f, 2_000, 100);
    // Client cannot claim own task.
    assert!(f.escrow.try_claim(&f.client, &id).is_err());
    // Cannot deliver before claim, approve before delivery, or refund early.
    assert!(f.escrow.try_deliver(&f.worker, &id, &BytesN::from_array(&f.env, &[0u8; 32])).is_err());
    assert!(f.escrow.try_approve(&f.client, &id).is_err());
    // Unknown task.
    assert!(f.escrow.try_get_task(&99).is_err());
    // Zero amount / past deadline rejected at creation.
    assert!(f.escrow.try_create_task(&f.client, &f.arbiter, &f.token, &0,
        &String::from_str(&f.env, "x"), &2_000, &100).is_err());
    assert!(f.escrow.try_create_task(&f.client, &f.arbiter, &f.token, &10,
        &String::from_str(&f.env, "x"), &500, &100).is_err());
}
