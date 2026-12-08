import type { Metadata, Viewport } from "next";
import { Plus_Jakarta_Sans } from "next/font/google";
import "./globals.css";

const plusJakarta = Plus_Jakarta_Sans({
  subsets: ["latin"],
  weight: ["400", "500", "600", "700"],
  display: "swap",
});

export function generateMetadata(): Metadata {
  const siteUrl =
    process.env.SITE_URL ??
    process.env.NEXT_PUBLIC_SITE_URL ??
    "https://removebgr.dev";

  return {
    metadataBase: new URL(siteUrl),
    title: {
      default: "remove-bgr",
      template: "%s | remove-bgr",
    },
    description:
      "Remove the background from a photo in seconds. Open-source and built in Rust.",
    applicationName: "remove-bgr",
    keywords: [
      "background remover",
      "remove background",
      "transparent png",
      "rust",
      "open source",
    ],
    openGraph: {
      type: "website",
      url: "/",
      title: "remove-bgr",
      description:
        "Remove the background from a photo in seconds. Open-source and built in Rust.",
      siteName: "remove-bgr",
    },
    twitter: {
      card: "summary_large_image",
      title: "remove-bgr",
      description:
        "Remove the background from a photo in seconds. Open-source and built in Rust.",
    },
    robots: {
      index: true,
      follow: true,
    },
  };
}

export const viewport: Viewport = {
  themeColor: "#F2F5F7",
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="en">
      <body className={plusJakarta.className}>{children}</body>
    </html>
  );
}
