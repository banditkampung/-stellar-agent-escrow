// Shared helpers: testnet accounts, friendbot funding, Soroban invocation.
import {
  Keypair, Networks, TransactionBuilder, Operation, Address, nativeToScVal,
  scValToNative, rpc, BASE_FEE, Asset, Horizon,
} from "@stellar/stellar-sdk";
import { createHash } from "node:crypto";
import { readFileSync, existsSync } from "node:fs";

export const RPC_URL = process.env.STELLAR_RPC_URL || "https://soroban-testnet.stellar.org";
export const HORIZON_URL = process.env.STELLAR_HORIZON_URL || "https://horizon-testnet.stellar.org";
export const NETWORK = Networks.TESTNET;
export const server = new rpc.Server(RPC_URL);
export const horizon = new Horizon.Server(HORIZON_URL);

// Native XLM SAC (Stellar Asset Contract) address on testnet is derived
// from the asset; the SDK computes it for us.
export const XLM_SAC = Asset.native().contractId(NETWORK);

export async function fundWithFriendbot(publicKey) {
  const res = await fetch(`https://friendbot.stellar.org?addr=${publicKey}`);
  if (!res.ok) throw new Error(`friendbot failed for ${publicKey}: ${res.status}`);
  return res.json();
}

export async function loadAccount(publicKey) {
  // Friendbot funding can take a few ledgers to become visible via RPC.
  for (let i = 0; ; i++) {
    try {
      return await server.getAccount(publicKey);
    } catch (e) {
      if (i >= 20) throw e;
      await new Promise((r) => setTimeout(r, 2000));
    }
  }
}

/// Invoke a contract function, sign with `keypair`, wait for success.
/// Returns { hash, returnValue } with returnValue decoded to native JS.
export async function invoke(keypair, contractId, method, args = []) {
  const account = await loadAccount(keypair.publicKey());
  const tx = new TransactionBuilder(account, { fee: BASE_FEE, networkPassphrase: NETWORK })
    .addOperation(Operation.invokeContractFunction({ contract: contractId, function: method, args }))
    .setTimeout(120)
    .build();
  const prepared = await server.prepareTransaction(tx);
  prepared.sign(keypair);
  const sent = await server.sendTransaction(prepared);
  if (sent.status === "ERROR") throw new Error(`send ${method} failed: ${JSON.stringify(sent.errorResult)}`);
  let got = await server.getTransaction(sent.hash);
  for (let i = 0; got.status === "NOT_FOUND" && i < 40; i++) {
    await new Promise((r) => setTimeout(r, 1500));
    got = await server.getTransaction(sent.hash);
  }
  if (got.status !== "SUCCESS") throw new Error(`${method} tx ${sent.hash} status ${got.status}`);
  return { hash: sent.hash, returnValue: got.returnValue ? scValToNative(got.returnValue) : null };
}

export const addr = (publicKey) => new Address(publicKey).toScVal();
export const i128 = (n) => nativeToScVal(BigInt(n), { type: "i128" });
export const u64 = (n) => nativeToScVal(BigInt(n), { type: "u64" });
export const u32 = (n) => nativeToScVal(n, { type: "u32" });
export const str = (s) => nativeToScVal(s, { type: "string" });
export const bytes32 = (buf) => nativeToScVal(buf, { type: "bytes" });

export const sha256 = (text) => createHash("sha256").update(text).digest();

export function loadDeployment() {
  const path = new URL("../deployment.json", import.meta.url);
  if (!existsSync(path)) throw new Error("deployment.json missing — run `npm run deploy` first");
  return JSON.parse(readFileSync(path, "utf8"));
}

export async function xlmBalance(publicKey) {
  const acct = await horizon.loadAccount(publicKey);
  const line = acct.balances.find((b) => b.asset_type === "native");
  return Number(line.balance);
}
