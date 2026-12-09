// Lints the desktop app's TypeScript/React (src/) and its Node scripts and tests.
// `pnpm lint` runs it; CI runs it on every push. server/ (the NAS server) is its own
// project with its own environment, so it isn't linted here.
import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";

export default tseslint.config(
  { ignores: ["dist/", "src-tauri/", "server/", "node_modules/", "docs/", "vendor/", "streamdeck/"] },
  // An eslint-disable comment that no longer hides anything is an error, so they stay honest.
  { linterOptions: { reportUnusedDisableDirectives: "error" } },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    rules: {
      // `catch {}`: deliberately ignored errors.
      "no-empty": ["error", { allowEmptyCatch: true }],
      // A leading underscore marks a name that's unused on purpose.
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_", caughtErrors: "none" }],
    },
  },
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: {
      // The two classic hook rules (the plugin's newer React Compiler rules are left off).
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "warn",
    },
  },
  {
    files: ["scripts/**/*.{js,mjs}", "tests/**/*.mjs", "*.config.{js,ts}"],
    languageOptions: { globals: globals.node },
  },
);
