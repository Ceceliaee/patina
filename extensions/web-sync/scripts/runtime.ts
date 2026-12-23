import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join } from "node:path";
import { Script } from "node:vm";
import { localeFiles, renderDefaultHtml, validateRegistry } from "./i18n/model.ts";

const ROOT = join(import.meta.dirname, "..");
export const targets = ["chromium", "firefox"] as const;
export type Target = typeof targets[number];
export const iconFiles = Object.fromEntries(
  [16, 20, 24, 32, 40, 48, 64, 128].map((size) => [size, `icons/icon-${size}.png`]),
);

export function outputPrefix(target: Target) {
  if (!targets.includes(target)) throw new Error(`Unknown Web Sync target: ${target}`);
  return `dist/extensions/${target}/unpacked/`;
}

// Type checking runs separately. The pinned Node runtime can rebuild both packages
// without third-party tools. Validate classic-script syntax without running it.
async function browserScript(root: string, file: string) {
  const source = await readFile(join(root, "src", file), "utf8");
  const js = stripTypeScriptTypes(source, { mode: "strip" });
  new Script(js, { filename: file });
  return js;
}

export async function buildGeneratedOutputs(root = ROOT, selected: readonly Target[] = targets) {
  const errors = validateRegistry();
  if (errors.length) throw new Error(errors.join("\n"));
  const shared = localeFiles();
  for (const name of ["background-status", "platform", "i18n", "options", "popup"]) {
    const source = name === "background-status" ? name : `ui/${name}`;
    shared.push({ name: `${name}.js`, content: await browserScript(root, `shared/${source}.ts`) });
  }
  for (const name of ["options.html", "popup.html"]) {
    const template = await readFile(join(root, "src/shared/ui", name), "utf8");
    shared.push({ name, content: renderDefaultHtml(template) });
  }
  const outputs: { relativePath: string; content: string }[] = [];
  const favicon = await browserScript(root, "shared/favicon.ts");
  const worker = await browserScript(root, "shared/background-worker.ts");
  for (const target of selected) {
    const adapter = await browserScript(root, `${target}/background.ts`);
    const background = `${adapter}\n${favicon}\n${worker}`;
    new Script(background, { filename: `${target}/background.js` });
    for (const { name, content } of [...shared, { name: "background.js", content: background }]) {
      outputs.push({ relativePath: outputPrefix(target) + name, content });
    }
  }
  // Package order must depend only on the slash-separated paths, even across OS locales.
  return outputs.sort((a, b) => a.relativePath < b.relativePath ? -1 : a.relativePath > b.relativePath ? 1 : 0);
}

export async function prepareTarget(target: Target) {
  const outputs = await buildGeneratedOutputs(ROOT, [target]);
  const dir = join(ROOT, outputPrefix(target));
  await rm(dir, { force: true, recursive: true });
  await mkdir(join(dir, "icons"), { recursive: true });
  for (const file of ["manifest.json", ...Object.values(iconFiles)]) {
    await cp(join(ROOT, "src", target, file), join(dir, file));
  }
  for (const output of outputs) {
    const file = join(ROOT, output.relativePath);
    await mkdir(dirname(file), { recursive: true });
    await writeFile(file, output.content);
  }
  return dir;
}

export async function checkGeneratedOutputs() {
  const outputs = await buildGeneratedOutputs();
  for (const { relativePath, content } of outputs) {
    const actual = await readFile(join(ROOT, relativePath), "utf8");
    if (actual !== content) throw new Error(`${relativePath} differs from generated output.`);
  }
  return outputs.length;
}
