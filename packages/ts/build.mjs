// Bundles the engine into dist/: ESM entry points plus standalone IIFE globals.
import { build } from "esbuild";
import { mkdir } from "node:fs/promises";

await mkdir("dist", { recursive: true });

const shared = {
  bundle: true,
  target: "es2020",
  sourcemap: false,
  legalComments: "none",
  minify: true,
  logLevel: "info",
};

await Promise.all([
  build({ ...shared, entryPoints: ["src/index.ts"], outfile: "dist/index.js", format: "esm" }),
  build({ ...shared, entryPoints: ["src/element.ts"], outfile: "dist/element.js", format: "esm" }),
  build({
    ...shared,
    entryPoints: ["src/index.ts"],
    outfile: "dist/ascii-engine.iife.js",
    format: "iife",
    globalName: "AsciiEngine",
  }),
  build({
    ...shared,
    entryPoints: ["src/element.ts"],
    outfile: "dist/ascii-engine.element.iife.js",
    format: "iife",
    globalName: "AsciiEngineElement",
  }),
]);
