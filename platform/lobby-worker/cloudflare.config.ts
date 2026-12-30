import { bindings, defineConfig, exports as cfExports } from "cf/config";

export default defineConfig({
  worker: {
    name: "redemption-lobby",
    entrypoint: "../../docs/lobby-worker.js",
    compatibilityDate: "2026-12-26",
    workersDev: true,
    exports: {
      LobbyDirectory: cfExports.durableObject({ storage: "sqlite" }),
    },
    env: {
      LOBBIES: bindings.durableObject({
        worker: "redemption-lobby",
        exportName: "LobbyDirectory",
      }),
    },
  },
});
