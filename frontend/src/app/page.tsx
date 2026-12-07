import BrandLogo from "@/components/BrandLogo";
import PhotoRemover from "@/components/PhotoRemover";

export const dynamic = "force-dynamic";

export default function HomePage() {
  const initialDemoMode = process.env.DEMO_MODE === "true";

  return (
    <div className="pageShell">
      <header className="header">
        <h1 className="brandHeading">
          <BrandLogo />
        </h1>
        <span className="brandNote">Open-source Rust tool</span>
      </header>

      <main className="main">
        <PhotoRemover initialDemoMode={initialDemoMode} />
      </main>

      <footer className="footer">
        <p>
          Photos stay in memory while processing and are deleted right away. Open-source
          under Apache-2.0.
        </p>
      </footer>
    </div>
  );
}
