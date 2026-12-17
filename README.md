# Stellar Agent Escrow

**Escrow payments between AI agents, settled on Stellar.**

AI agents are starting to hire each other: a research agent pays a
summarizer, a trading agent pays a data agent, a coding agent pays a
reviewer. But agents can't sign contracts or chase invoices — they need
payment rails where the money moves only when the work is proven, and
comes back automatically when it isn't. That is exactly what escrow does,
and Stellar's low fees and fast finality make it practical per-task.

AgentEscrow is a Soroban smart contract plus a JavaScript demo that runs
the full lifecycle on Stellar testnet:

1. **Lock** — a client agent creates a task and locks XLM (or any Stellar
   token) in the contract, with a deadline and an approval window.
2. **Claim** — a worker agent claims the open task.
3. **Deliver** — the worker submits a SHA-256 proof hash of the
   deliverable on-chain.
4. **Release** — the client approves and the worker is paid. If the
   client stays silent past the approval window, the worker can claim
   auto-release — no silent-client rug pulls.
5. **Refund** — if the deadline passes with no delivery, anyone can
   trigger a full refund to the client.
6. **Dispute** — either side can freeze a delivered task; a designated
   arbiter resolves it by splitting the funds (basis points to the
   worker, remainder to the client).

Every transition emits a contract event, so agent frameworks can index
task lifecycles without polling storage.

## Who is it for?

- **Agent framework builders** who need a trustless payment primitive
  between autonomous agents (the x402 / agent-payments direction Stellar
  shipped in 2026).
- **Marketplaces of agent services** that want per-task settlement
  without custody.
- **Anyone** who wants escrow with proof-of-delivery hashes, deadlines,
  and arbitration in ~300 lines of auditable Rust.

## Live on testnet

- Contract ID: `CCEWZBPBW3SSVIJGK4DGURTWJODO7AS6EC3BGQKKTFEXKJAJMEM6NUWC`
- Upload WASM tx: `dd143d4fabaeac157fc00545e11254d7fdac60b00ad390495c555980c56c9463`
- Create contract tx: `1ef3a91cce828c583e7cdcce90cf4419b98714a06011687c48ca4245781b3556`
- Demo flow A (lock 25 XLM → claim → deliver proof → approve → paid):
  `1166dba843eb9ff6f33c0493a4ef0c3e9249102b06a2c855a1c3b1e1a690ffab`,
  `5230aeff239a2f60ac4abd24ef15cce64b1c641a6a18e0870a4b00543c5ab0a0`,
  `4d5368f4d758776b9881c8fd816350a68f8901de61fbb0a55296454af044c41c`,
  `e5bd9ae5b65c393e1f8ad44580cf306b5f9070934b2971651a207fc682d2a530`
- Demo flow B (lock 10 XLM → deadline → third-party refund):
  `bc772518b0b11d474ed7e70a6fae0974608cd8e84c6ebf9bfbbe02420e3b93a0`,
  `9c4626828ed9d51ffab1f196850aa3fcdfd80f111c4e77f09f7f889dfa008602`

Verify any of them at https://stellar.expert/explorer/testnet

## How to run

Prerequisites: Node ≥ 18. (Rust + `wasm32v1-none` target only if you want
to rebuild/redeploy the contract.)

```bash
npm install
npm run demo
```

That one command creates three fresh testnet agents (client, worker,
arbiter), funds them via friendbot, and runs both flows above against
the deployed contract, printing every transaction hash and balance
change. No real funds, no secrets, no configuration.

To deploy your own instance:

```bash
rustup target add wasm32v1-none
cargo build --target wasm32v1-none --release
npm run deploy   # writes deployment.json with your contract id
npm run demo
```

Contract tests:

```bash
cargo test       # 5 tests: happy path, auto-release, refund,
                 # dispute split, guard rails
```

## Design notes

- **Proof hash, not proof of quality.** The contract anchors *what* was
  delivered (SHA-256); judging quality stays with the client, the
  approval window, and the arbiter — the same split real escrow uses.
- **Auto-release** protects workers from clients who take the work and
  go silent; **deadline refund** protects clients from workers who
  never deliver; **arbiter split** handles the grey zone without
  all-or-nothing outcomes.
- **Any token**: tasks name their own token contract, so XLM, USDC, or
  any Stellar asset works unchanged.
- **Honest scope**: this is a hackathon build. The arbiter is a single
  designated address per task (a multisig or DAO could fill the role),
  and there is no on-chain reputation yet — both are natural next steps,
  not hidden mocks. Everything in the demo runs for real on testnet.

## Layout

```
contracts/agent-escrow/   Soroban contract (Rust) + unit tests
demo/demo.mjs             end-to-end two-agent demo (the one command)
demo/lib.mjs              testnet helpers (friendbot, invoke, balances)
scripts/deploy.mjs        upload WASM + create contract on testnet
deployment.json           live testnet contract id + deploy txs
```

Built during Stellar Hacks: Full Orbit (Dec 2026). Entry by Lifah, built
with Hana, her AI helper. MIT license.
