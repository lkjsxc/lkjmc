// English in-game wording is looked up by message ID, so reworded copy never breaks acceptance flows.
import { readFileSync } from "node:fs";
const root = new URL("../../", import.meta.url);
const read = (path) => JSON.parse(readFileSync(new URL(path, root), "utf8"));
const shared = read("locales/en.json");
const overlay = read("plugins/common/src/main/resources/locales/game.en.json");

/** Render a message; parameters are positional ({0}, {1}) and unspecified ones stay as a marker. */
export function msg(id, ...params) {
  const template = overlay[id] ?? shared[id];
  if (template === undefined) throw new Error(`Unknown message id ${id}`);
  return template.replace(/\{(\w+)\}/g, (_, key) => (params[Number(key)] ?? "\u0000"));
}

/** The text before the first unspecified parameter, safe for `includes` on a chat line. */
export function head(id, ...params) {
  return msg(id, ...params).split("\u0000")[0];
}
