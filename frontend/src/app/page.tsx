import PhotoRemover from "@/components/PhotoRemover";

export const dynamic = "force-dynamic";

export default function HomePage() {
  const initialDemoMode = process.env.DEMO_MODE === "true";

  return (
    <div className="pageShell">
      <header className="header">
        <h1 className="brand">Remove BGR</h1>
      </header>

      <main className="main">
        <PhotoRemover initialDemoMode={initialDemoMode} />
      </main>

      <footer className="footer">
        <p>Photos stay in memory while processing and are deleted right away.</p>
      </footer>
    </div>
  );
}
