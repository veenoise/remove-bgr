import { ImageResponse } from "next/og";

export const size = {
  width: 1200,
  height: 630,
};

export const contentType = "image/png";

export default function OpenGraphImage() {
  return new ImageResponse(
    (
      <div
        style={{
          width: "100%",
          height: "100%",
          display: "flex",
          flexDirection: "column",
          justifyContent: "center",
          padding: "72px 84px",
          background: "#F2F5F7",
          color: "#16202A",
          fontFamily: "sans-serif",
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 28,
            marginBottom: 32,
          }}
        >
          <div
            style={{
              width: 108,
              height: 108,
              borderRadius: 28,
              background: "#FFFFFF",
              border: "2px solid #CFDCE4",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <svg width="82" height="82" viewBox="0 0 64 64" fill="none">
              <rect x="8" y="8" width="10" height="10" rx="2" fill="#E8EEF2" />
              <rect x="18" y="18" width="10" height="10" rx="2" fill="#E8EEF2" />
              <path
                d="M18 37L10 35M18 42L9 44M21 47L14 53"
                stroke="#C85A32"
                strokeWidth="4"
                strokeLinecap="round"
              />
              <path
                d="M46 37L54 35M46 42L55 44M43 47L50 53"
                stroke="#C85A32"
                strokeWidth="4"
                strokeLinecap="round"
              />
              <path
                d="M21 29C16 25 14 19 17 15C19 12 23 13 24 17"
                stroke="#C85A32"
                strokeWidth="4.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <path
                d="M43 29C48 25 50 19 47 15C45 12 41 13 40 17"
                stroke="#C85A32"
                strokeWidth="4.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <ellipse cx="32" cy="38" rx="15" ry="11" fill="#C85A32" />
              <circle cx="26" cy="28" r="3.4" fill="#FFFFFF" />
              <circle cx="38" cy="28" r="3.4" fill="#FFFFFF" />
              <circle cx="26" cy="28" r="1.6" fill="#16202A" />
              <circle cx="38" cy="28" r="1.6" fill="#16202A" />
              <path
                d="M27 41C29 43.5 35 43.5 37 41"
                stroke="#FFFFFF"
                strokeWidth="2.4"
                strokeLinecap="round"
              />
            </svg>
          </div>
          <div
            style={{
              display: "flex",
              fontSize: 72,
              fontWeight: 700,
              letterSpacing: "-0.03em",
            }}
          >
            <span>remove-bg</span>
            <span style={{ color: "#C85A32" }}>r</span>
          </div>
        </div>

        <div
          style={{
            fontSize: 38,
            fontWeight: 600,
            lineHeight: 1.3,
            maxWidth: 880,
            marginBottom: 18,
          }}
        >
          Remove the background from a photo in seconds.
        </div>

        <div
          style={{
            fontSize: 26,
            color: "#4A5A6A",
          }}
        >
          Open-source and built in Rust. Photos stay in memory and are deleted right away.
        </div>
      </div>
    ),
    { ...size },
  );
}
