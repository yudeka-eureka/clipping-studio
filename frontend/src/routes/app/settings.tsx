import { createFileRoute } from "@tanstack/react-router";
import { DesktopSettingsPage } from "@/components/pages/DesktopSettingsPage";
import { SettingsPage } from "@/components/pages/SettingsPage";
import { isTauri } from "@/lib/runtime";

export const Route = createFileRoute("/app/settings")({
  head: () => ({
    meta: [
      { title: "Studio Settings & Preferences \u2014 Clipping Studio" },
      {
        name: "description",
        content:
          "Manage your creator profile, AI model API keys, and default pipeline configurations.",
      },
      { property: "og:title", content: "Studio Settings & Preferences \u2014 Clipping Studio" },
      {
        property: "og:description",
        content:
          "Manage your creator profile, AI model API keys, and default pipeline configurations.",
      },
      { property: "og:type", content: "website" },
      { name: "twitter:card", content: "summary_large_image" },
    ],
  }),
  component: Page,
});

function Page() {
  // The desktop app has no API keys to manage: installed agents, MCP and System Doctor instead.
  return isTauri() ? <DesktopSettingsPage /> : <SettingsPage />;
}
