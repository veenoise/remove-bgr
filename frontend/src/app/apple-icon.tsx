import { ImageResponse } from "next/og";

export const size = {
  width: 180,
  height: 180,
};

export const contentType = "image/png";

export default function AppleIcon() {
  return new ImageResponse(
    (
      <div
        style={{
          width: "100%",
          height: "100%",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          background: "#FFFFFF",
          borderRadius: 40,
        }}
      >
        <svg width="144" height="144" viewBox="0 0 64 64" fill="none">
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
    ),
    { ...size },
  );
}
