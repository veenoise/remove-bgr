import type { MetadataRoute } from "next";

export default function manifest(): MetadataRoute.Manifest {
  return {
    name: "remove-bgr",
    short_name: "remove-bgr",
    description:
      "Remove the background from a photo in seconds. Open-source and built in Rust.",
    start_url: "/",
    display: "standalone",
    background_color: "#F2F5F7",
    theme_color: "#1B5E8A",
    icons: [
      {
        src: "/icon.svg",
        sizes: "any",
        type: "image/svg+xml",
      },
      {
        src: "/apple-icon",
        sizes: "180x180",
        type: "image/png",
      },
    ],
  };
}
