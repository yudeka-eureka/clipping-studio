import { createFileRoute } from "@tanstack/react-router";
import { ProjectClipsDetailPage } from "@/components/pages/ProjectClipsDetailPage";

export const Route = createFileRoute("/app/clips/$id")({
  head: () => ({
    meta: [
      { title: "Klip Proyek — Clipping Studio" },
      {
        name: "description",
        content:
          "Tinjau klip hasil AI, rapikan titik potong, render ulang, lalu unduh atau posting.",
      },
      { property: "og:type", content: "website" },
    ],
  }),
  component: Page,
});

function Page() {
  const { id } = Route.useParams();
  return <ProjectClipsDetailPage jobId={id} />;
}
