import type { Config } from "tailwindcss";

const config: Config = {
  darkMode: "class",
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        studio: {
          bg: "#07070B",
          glass: "rgba(18, 18, 28, 0.62)",
          elevated: "rgba(24, 24, 38, 0.72)",
          indigo: "#6366F1",
          magenta: "#EC4899",
          cyan: "#06B6D4",
          text: "#F5F5FA",
          secondary: "#C4C4D4",
          muted: "#B4B4C4",
        },
      },
      fontFamily: {
        sans: ['"Inter"', "system-ui", "-apple-system", "sans-serif"],
        mono: ['"Inter"', "system-ui", "-apple-system", "sans-serif"],
      },
      boxShadow: {
        omnibar:
          "0 24px 64px -18px rgba(0, 0, 0, 0.85), 0 0 42px -14px rgba(99, 102, 241, 0.25), inset 0 1px 0 0 rgba(255, 255, 255, 0.14)",
        "omnibar-focus":
          "0 24px 70px -16px rgba(0, 0, 0, 0.9), 0 0 54px -12px rgba(236, 72, 153, 0.34), 0 0 36px -12px rgba(6, 182, 212, 0.28), inset 0 1px 0 0 rgba(255, 255, 255, 0.22)",
        glass:
          "0 20px 50px -16px rgba(0, 0, 0, 0.75), inset 0 1px 0 0 rgba(255, 255, 255, 0.1)",
      },
    },
  },
  plugins: [],
};

export default config;
