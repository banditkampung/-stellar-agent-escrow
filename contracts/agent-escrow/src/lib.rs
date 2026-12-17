//! AgentEscrow — escrow payments between AI agents on Stellar.
//!
//! A client agent locks XLM (or any Stellar token) for a task. A worker
//! agent claims the task, does the work off-chain, and submits a proof hash
//! (e.g. SHA-256 of the deliverable). Funds release to the worker when the
//! client approves, or automatically after an approval window if the client
//! stays silent. If the worker never delivers before the deadline, the
//! client is refunded. Either side can raise a dispute, which freezes the
//! escrow for a designated arbiter to resolve by splitting the funds.
//!
//! State machine per task:
//!   Open -> Claimed -> Delivered -> Released
//!     |        |           |
//!     |        |           +-> Disputed -> Resolved (arbiter split)
//!     +--------+-> Refunded (deadline passed, no delivery)
//!
//! Every transition emits an event so agent frameworks can index task
//! lifecycles without polling storage.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, Address, BytesN,
    Env, String,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[contracttype]
pub enum Status {
    Open = 0,
    Claimed = 1,
    Delivered = 2,
    Released = 3,
    Refunded = 4,
    Disputed = 5,
    Resolved = 6,
}

#[derive(Clone)]
#[contracttype]
pub struct Task {
    pub client: Address,
    pub worker: Option<Address>,
    pub arbiter: Address,
    pub token: Address,
    pub amount: i128,
    /// Short human/agent-readable task spec (or a URI / hash of a full spec).
    pub spec: String,
    /// Ledger timestamp after which an undelivered task can be refunded.
    pub deadline: u64,
    /// Seconds the client has to approve/dispute after delivery before the
    /// worker may claim auto-release.
    pub approval_window: u64,
    pub delivered_at: u64,
    pub proof_hash: Option<BytesN<32>>,
    pub status: Status,
}

#[contracttype]
enum DataKey {
    Task(u64),
    NextId,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    TaskNotFound = 1,
    InvalidAmount = 2,
    InvalidDeadline = 3,
    WrongStatus = 4,
    NotClient = 5,
    NotWorker = 6,
    NotArbiter = 7,
    DeadlinePassed = 8,
    DeadlineNotReached = 9,
    ApprovalWindowOpen = 10,
    InvalidSplit = 11,
    SelfClaim = 12,
}

const DAY_IN_LEDGERS: u32 = 17_280; // ~5s ledgers

#[contract]
pub struct AgentEscrow;

#[contractimpl]
impl AgentEscrow {
    /// Create a task and lock `amount` of `token` from the client.
    /// Returns the new task id.
    pub fn create_task(
        env: Env,
        client: Address,
        arbiter: Address,
        token: Address,
        amount: i128,
        spec: String,
        deadline: u64,
        approval_window: u64,
    ) -> Result<u64, Error> {
        client.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        if deadline <= env.ledger().timestamp() {
            return Err(Error::InvalidDeadline);
        }

        let id: u64 = env.storage().instance().get(&DataKey::NextId).unwrap_or(0);
        env.storage().instance().set(&DataKey::NextId, &(id + 1));

        // Lock the funds in this contract.
        token::Client::new(&env, &token).transfer(
            &client,
            &env.current_contract_address(),
            &amount,
        );

        let task = Task {
            client: client.clone(),
            worker: None,
            arbiter,
            token,
            amount,
            spec,
            deadline,
            approval_window,
            delivered_at: 0,
            proof_hash: None,
            status: Status::Open,
        };
        Self::save(&env, id, &task);

        env.events()
            .publish((symbol_short!("created"), id), (client, amount, deadline));
        Ok(id)
    }

    /// A worker agent claims an open task.
    pub fn claim(env: Env, worker: Address, id: u64) -> Result<(), Error> {
        worker.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Open {
            return Err(Error::WrongStatus);
        }
        if env.ledger().timestamp() >= task.deadline {
            return Err(Error::DeadlinePassed);
        }
        if worker == task.client {
            return Err(Error::SelfClaim);
        }
        task.worker = Some(worker.clone());
        task.status = Status::Claimed;
        Self::save(&env, id, &task);
        env.events().publish((symbol_short!("claimed"), id), worker);
        Ok(())
    }

    /// Worker submits a proof hash of the completed deliverable.
    pub fn deliver(
        env: Env,
        worker: Address,
        id: u64,
        proof_hash: BytesN<32>,
    ) -> Result<(), Error> {
        worker.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Claimed {
            return Err(Error::WrongStatus);
        }
        if task.worker.as_ref() != Some(&worker) {
            return Err(Error::NotWorker);
        }
        if env.ledger().timestamp() >= task.deadline {
            return Err(Error::DeadlinePassed);
        }
        task.proof_hash = Some(proof_hash.clone());
        task.delivered_at = env.ledger().timestamp();
        task.status = Status::Delivered;
        Self::save(&env, id, &task);
        env.events()
            .publish((symbol_short!("delivered"), id), proof_hash);
        Ok(())
    }

    /// Client approves the delivery: funds release to the worker.
    pub fn approve(env: Env, client: Address, id: u64) -> Result<(), Error> {
        client.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Delivered {
            return Err(Error::WrongStatus);
        }
        if task.client != client {
            return Err(Error::NotClient);
        }
        Self::pay_out(&env, &task, &task.worker.clone().unwrap(), task.amount);
        task.status = Status::Released;
        Self::save(&env, id, &task);
        env.events()
            .publish((symbol_short!("released"), id), task.amount);
        Ok(())
    }

    /// Worker claims auto-release after the approval window lapses with no
    /// client action. Protects workers from silent clients.
    pub fn auto_release(env: Env, worker: Address, id: u64) -> Result<(), Error> {
        worker.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Delivered {
            return Err(Error::WrongStatus);
        }
        if task.worker.as_ref() != Some(&worker) {
            return Err(Error::NotWorker);
        }
        if env.ledger().timestamp() < task.delivered_at + task.approval_window {
            return Err(Error::ApprovalWindowOpen);
        }
        Self::pay_out(&env, &task, &worker, task.amount);
        task.status = Status::Released;
        Self::save(&env, id, &task);
        env.events()
            .publish((symbol_short!("released"), id), task.amount);
        Ok(())
    }

    /// Refund the client when the deadline passes with no delivery.
    /// Callable by anyone (funds always go to the client).
    pub fn refund(env: Env, id: u64) -> Result<(), Error> {
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Open && task.status != Status::Claimed {
            return Err(Error::WrongStatus);
        }
        if env.ledger().timestamp() < task.deadline {
            return Err(Error::DeadlineNotReached);
        }
        let client = task.client.clone();
        Self::pay_out(&env, &task, &client, task.amount);
        task.status = Status::Refunded;
        Self::save(&env, id, &task);
        env.events()
            .publish((symbol_short!("refunded"), id), task.amount);
        Ok(())
    }

    /// Client or worker freezes a delivered task for arbitration.
    pub fn dispute(env: Env, caller: Address, id: u64) -> Result<(), Error> {
        caller.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Delivered {
            return Err(Error::WrongStatus);
        }
        if caller != task.client && Some(&caller) != task.worker.as_ref() {
            return Err(Error::NotClient);
        }
        task.status = Status::Disputed;
        Self::save(&env, id, &task);
        env.events().publish((symbol_short!("disputed"), id), caller);
        Ok(())
    }

    /// Arbiter resolves a dispute: `worker_bps` basis points of the amount
    /// go to the worker, the remainder back to the client.
    pub fn resolve(
        env: Env,
        arbiter: Address,
        id: u64,
        worker_bps: u32,
    ) -> Result<(), Error> {
        arbiter.require_auth();
        let mut task = Self::load(&env, id)?;
        if task.status != Status::Disputed {
            return Err(Error::WrongStatus);
        }
        if task.arbiter != arbiter {
            return Err(Error::NotArbiter);
        }
        if worker_bps > 10_000 {
            return Err(Error::InvalidSplit);
        }
        let worker_amount = task.amount * worker_bps as i128 / 10_000;
        let client_amount = task.amount - worker_amount;
        if worker_amount > 0 {
            Self::pay_out(&env, &task, &task.worker.clone().unwrap(), worker_amount);
        }
        if client_amount > 0 {
            let client = task.client.clone();
            Self::pay_out(&env, &task, &client, client_amount);
        }
        task.status = Status::Resolved;
        Self::save(&env, id, &task);
        env.events()
            .publish((symbol_short!("resolved"), id), worker_bps);
        Ok(())
    }

    pub fn get_task(env: Env, id: u64) -> Result<Task, Error> {
        Self::load(&env, id)
    }

    pub fn task_count(env: Env) -> u64 {
        env.storage().instance().get(&DataKey::NextId).unwrap_or(0)
    }
}

impl AgentEscrow {
    fn load(env: &Env, id: u64) -> Result<Task, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::Task(id))
            .ok_or(Error::TaskNotFound)
    }

    fn save(env: &Env, id: u64, task: &Task) {
        let key = DataKey::Task(id);
        env.storage().persistent().set(&key, task);
        env.storage()
            .persistent()
            .extend_ttl(&key, DAY_IN_LEDGERS, 30 * DAY_IN_LEDGERS);
        env.storage()
            .instance()
            .extend_ttl(DAY_IN_LEDGERS, 30 * DAY_IN_LEDGERS);
    }

    fn pay_out(env: &Env, task: &Task, to: &Address, amount: i128) {
        token::Client::new(env, &task.token).transfer(
            &env.current_contract_address(),
            to,
            &amount,
        );
    }
}

#[cfg(test)]
mod test;
