import { createFileRoute } from "@tanstack/react-router";
import { ProjectsGalleryPage } from "@/components/pages/ProjectsGalleryPage";

export const Route = createFileRoute("/app/clips/")({
  head: () => ({
    meta: [
      { title: "Proyek — Clipping Studio" },
      {
        name: "description",
        content: "Semua proyek video Anda: cari, saring, dan buka hasil klip dari satu galeri.",
      },
      { property: "og:title", content: "Proyek — Clipping Studio" },
      {
        property: "og:description",
        content: "Semua proyek video Anda: cari, saring, dan buka hasil klip dari satu galeri.",
      },
      { property: "og:type", content: "website" },
      { name: "twitter:card", content: "summary_large_image" },
    ],
  }),
  component: ProjectsGalleryPage,
});
