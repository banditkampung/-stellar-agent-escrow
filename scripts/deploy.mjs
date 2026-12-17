// Deploy the AgentEscrow contract to Stellar testnet.
// Uploads the compiled WASM, creates the contract instance, and writes
// deployment.json (contract id + tx hashes) for the demo and README.
//
// Prereq: cargo build --target wasm32v1-none --release
import {
  Keypair, TransactionBuilder, Operation, Address, rpc, BASE_FEE, hash,
} from "@stellar/stellar-sdk";
import { readFileSync, writeFileSync } from "node:fs";
import { server, NETWORK, fundWithFriendbot } from "../demo/lib.mjs";

const WASM_PATH = new URL(
  "../target/wasm32v1-none/release/agent_escrow.wasm",
  import.meta.url,
);

async function submit(keypair, op, label) {
  const { loadAccount } = await import("../demo/lib.mjs"); const account = await loadAccount(keypair.publicKey());
  const tx = new TransactionBuilder(account, { fee: BASE_FEE, networkPassphrase: NETWORK })
    .addOperation(op)
    .setTimeout(120)
    .build();
  const prepared = await server.prepareTransaction(tx);
  prepared.sign(keypair);
  const sent = await server.sendTransaction(prepared);
  if (sent.status === "ERROR") throw new Error(`${label} send failed`);
  let got = await server.getTransaction(sent.hash);
  for (let i = 0; got.status === "NOT_FOUND" && i < 40; i++) {
    await new Promise((r) => setTimeout(r, 1500));
    got = await server.getTransaction(sent.hash);
  }
  if (got.status !== "SUCCESS") throw new Error(`${label} tx ${sent.hash} status ${got.status}`);
  console.log(`${label}: ${sent.hash}`);
  return { hash: sent.hash, returnValue: got.returnValue };
}

const deployer = Keypair.random();
console.log(`Deployer (testnet only): ${deployer.publicKey()}`);
await fundWithFriendbot(deployer.publicKey());

const wasm = readFileSync(WASM_PATH);
console.log(`WASM size: ${wasm.length} bytes`);
const wasmHash = hash(wasm);

const upload = await submit(
  deployer,
  Operation.uploadContractWasm({ wasm }),
  "upload wasm",
);

const create = await submit(
  deployer,
  Operation.createCustomContract({
    address: new Address(deployer.publicKey()),
    wasmHash,
    salt: hash(Buffer.from("agent-escrow-v1")),
  }),
  "create contract",
);

// The contract id is the return value (an Address ScVal).
const { scValToNative } = await import("@stellar/stellar-sdk");
const contractId = scValToNative(create.returnValue);
console.log(`Contract ID: ${contractId}`);

const deployment = {
  network: "testnet",
  contractId,
  deployer: deployer.publicKey(),
  uploadTx: upload.hash,
  createTx: create.hash,
  deployedAt: new Date().toISOString(),
};
writeFileSync(new URL("../deployment.json", import.meta.url), JSON.stringify(deployment, null, 2));
console.log("Wrote deployment.json");
