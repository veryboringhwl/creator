import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";

export function creatorBin(): string {
  const fromEnv = process.env["CREATOR_BIN"];
  if (fromEnv?.trim()) return fromEnv.trim();

  try {
    const config = JSON.parse(readFileSync("creator.json", "utf8")) as { bin?: unknown };
    if (typeof config.bin === "string" && existsSync(config.bin)) return config.bin;
  } catch (error) {
    if ((error as { code?: string }).code !== "ENOENT") throw error;
  }

  const probe = spawnSync("creator", ["--version"], { stdio: "ignore" });
  if (probe.status === 0) return "creator";

  throw new Error(
    "creator not found. Set CREATOR_BIN to the creator executable or re-run the scaffold."
  );
}
