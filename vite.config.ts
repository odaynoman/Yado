import { defineConfig } from "vite";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
/** What X, WhatsApp and others show for a link to the online preview. */
const shareCard = () => {
  const page = "https://odaynoman.github.io/Yado/";
  const title = "Yado Notch: a notch for Windows";
  const text =
    "File shelf, clipboard history, tasks, focus timer, music and notes, one move away. Try it in your browser.";
  const meta = (key: string, name: string, content: string) => ({
    tag: "meta",
    attrs: { [key]: name, content },
    injectTo: "head" as const,
  });
  return {
    name: "share-card",
    transformIndexHtml: () => [
      meta("name", "description", text),
      meta("property", "og:type", "website"),
      meta("property", "og:url", page),
      meta("property", "og:title", title),
      meta("property", "og:description", text),
      meta("property", "og:image", `${page}share.png`),
      meta("property", "og:image:width", "1280"),
      meta("property", "og:image:height", "640"),
      meta("name", "twitter:card", "summary_large_image"),
      meta("name", "twitter:title", title),
      meta("name", "twitter:description", text),
      meta("name", "twitter:image", `${page}share.png`),
    ],
  };
};

export default defineConfig(async ({ mode }) => ({
  plugins: mode === "online" ? [shareCard()] : [],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
