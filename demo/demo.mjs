// End-to-end demo: two AI agents settle a paid task through AgentEscrow
// on Stellar testnet. No real funds — friendbot pays for everything.
//
//   npm install && npm run demo
//
// Flow A (happy path): client locks 25 XLM -> worker claims -> worker
//   delivers a proof hash -> client approves -> worker is paid.
// Flow B (timeout):    client locks 10 XLM with a short deadline -> nobody
//   delivers -> after the deadline anyone triggers the refund.
import { Keypair } from "@stellar/stellar-sdk";
import {
  invoke, addr, i128, u64, str, bytes32, sha256, fundWithFriendbot,
  loadDeployment, xlmBalance, XLM_SAC,
} from "./lib.mjs";

const XLM = 10_000_000n; // stroops per XLM
const { contractId } = loadDeployment();
console.log(`AgentEscrow contract: ${contractId}\n`);

const client = Keypair.random();   // "research-client-agent"
const worker = Keypair.random();   // "summarizer-worker-agent"
const arbiter = Keypair.random();  // neutral dispute resolver
for (const [name, kp] of [["client", client], ["worker", worker], ["arbiter", arbiter]]) {
  await fundWithFriendbot(kp.publicKey());
  console.log(`${name} agent funded: ${kp.publicKey()}`);
}

const now = () => Math.floor(Date.now() / 1000);

// --- Flow A -------------------------------------------------------------
console.log("\n--- Flow A: paid task, delivered and approved ---");
const created = await invoke(client, contractId, "create_task", [
  addr(client.publicKey()), addr(arbiter.publicKey()), addr(XLM_SAC),
  i128(25n * XLM), str("Summarize 10 papers on agent payments; return markdown digest"),
  u64(now() + 3600), u64(600),
]);
const taskId = created.returnValue;
console.log(`task #${taskId} created, 25 XLM locked  tx ${created.hash}`);

const claimed = await invoke(worker, contractId, "claim", [addr(worker.publicKey()), u64(taskId)]);
console.log(`worker claimed task #${taskId}          tx ${claimed.hash}`);

const deliverable = "# Digest\nAgent payments settle best with escrow + proof hashes...";
const delivered = await invoke(worker, contractId, "deliver", [
  addr(worker.publicKey()), u64(taskId), bytes32(sha256(deliverable)),
]);
console.log(`worker delivered proof sha256:${sha256(deliverable).toString("hex").slice(0, 16)}…  tx ${delivered.hash}`);

const workerBefore = await xlmBalance(worker.publicKey());
const approved = await invoke(client, contractId, "approve", [addr(client.publicKey()), u64(taskId)]);
const workerAfter = await xlmBalance(worker.publicKey());
console.log(`client approved, escrow released       tx ${approved.hash}`);
console.log(`worker balance: ${workerBefore} -> ${workerAfter} XLM (+${(workerAfter - workerBefore).toFixed(7)})`);

// --- Flow B -------------------------------------------------------------
console.log("\n--- Flow B: no delivery, deadline refund ---");
const createdB = await invoke(client, contractId, "create_task", [
  addr(client.publicKey()), addr(arbiter.publicKey()), addr(XLM_SAC),
  i128(10n * XLM), str("Translate this contract to Bahasa Indonesia"),
  u64(now() + 25), u64(600),
]);
const taskB = createdB.returnValue;
console.log(`task #${taskB} created, 10 XLM locked, deadline in 25s  tx ${createdB.hash}`);
console.log("waiting for the deadline to pass…");
await new Promise((r) => setTimeout(r, 30_000));

const clientBefore = await xlmBalance(client.publicKey());
const refunded = await invoke(arbiter, contractId, "refund", [u64(taskB)]);
const clientAfter = await xlmBalance(client.publicKey());
console.log(`refund triggered by a third party      tx ${refunded.hash}`);
console.log(`client balance: ${clientBefore} -> ${clientAfter} XLM (+${(clientAfter - clientBefore).toFixed(7)})`);

console.log("\nDone. Verify any tx at https://stellar.expert/explorer/testnet");
