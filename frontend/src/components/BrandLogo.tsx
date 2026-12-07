import styles from "./BrandLogo.module.css";

export default function BrandLogo() {
  return (
    <span className={styles.logo} aria-label="remove-bgr">
      <span className={styles.badge} aria-hidden="true">
        <svg
          width="30"
          height="30"
          viewBox="0 0 64 64"
          fill="none"
          xmlns="http://www.w3.org/2000/svg"
        >
          {/* Subtle transparency-checker corner behind the crab */}
          <rect x="6" y="6" width="10" height="10" rx="2" fill="#E8EEF2" />
          <rect x="16" y="16" width="10" height="10" rx="2" fill="#E8EEF2" />
          <rect x="6" y="26" width="10" height="10" rx="2" fill="#F2F5F7" />

          {/* Crab legs */}
          <path
            d="M18 36L10 34M18 41L9 43M21 46L14 52"
            stroke="#C85A32"
            strokeWidth="4"
            strokeLinecap="round"
          />
          <path
            d="M46 36L54 34M46 41L55 43M43 46L50 52"
            stroke="#C85A32"
            strokeWidth="4"
            strokeLinecap="round"
          />

          {/* Crab claws */}
          <path
            d="M21 28C16 24 14 18 17 14C19 11 23 12 24 16"
            stroke="#C85A32"
            strokeWidth="4.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M43 28C48 24 50 18 47 14C45 11 41 12 40 16"
            stroke="#C85A32"
            strokeWidth="4.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />

          {/* Crab shell */}
          <ellipse cx="32" cy="37" rx="15" ry="11" fill="#C85A32" />

          {/* Eyes */}
          <circle cx="26" cy="27" r="3.4" fill="#FFFFFF" />
          <circle cx="38" cy="27" r="3.4" fill="#FFFFFF" />
          <circle cx="26" cy="27" r="1.6" fill="#16202A" />
          <circle cx="38" cy="27" r="1.6" fill="#16202A" />

          {/* Friendly smile */}
          <path
            d="M27 40C29 42.5 35 42.5 37 40"
            stroke="#FFFFFF"
            strokeWidth="2.4"
            strokeLinecap="round"
          />
        </svg>
      </span>
      <span className={styles.wordmark}>
        remove-bg<span className={styles.rustLetter}>r</span>
      </span>
    </span>
  );
}
