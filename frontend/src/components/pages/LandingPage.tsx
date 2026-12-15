import { useState } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useAuth } from "@/lib/auth-context";
import { useI18n } from "@/lib/i18n";

function BrandWordmark({ label }: { label: string }) {
  return (
    <>
      <span className="wordmark-badge" aria-hidden="true">
        <svg viewBox="0 0 64 64" fill="none">
          <circle cx="44" cy="13.5" r="4.5" stroke="#e9ddff" strokeWidth="3.4" />
          <path d="M41 17.5 L20.5 52" stroke="#e9ddff" strokeWidth="3.8" strokeLinecap="round" />
          <rect
            x="8"
            y="24.5"
            width="48"
            height="19.5"
            rx="3.2"
            fill="#573f98"
            stroke="#ffffff"
            strokeWidth="3"
          />
          <rect x="12" y="27.4" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="18.5" y="27.4" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="41.5" y="27.4" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="48" y="27.4" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="12" y="38.6" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="18.5" y="38.6" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="41.5" y="38.6" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <rect x="48" y="38.6" width="4" height="2.6" rx="0.7" fill="#ffffff" />
          <path d="M23 17.5 L43.5 52" stroke="#573f98" strokeWidth="6.4" strokeLinecap="round" />
          <circle cx="20" cy="13.5" r="4.5" stroke="#ffffff" strokeWidth="3.4" />
          <path d="M23 17.5 L43.5 52" stroke="#ffffff" strokeWidth="3.8" strokeLinecap="round" />
          <circle cx="32.2" cy="32.8" r="2.3" fill="#e9ddff" />
        </svg>
      </span>
      <span className="wordmark-text">{label}</span>
    </>
  );
}

export function LandingPage() {
  const { user, openAuthModal } = useAuth();
  const { locale, toggleLocale, t } = useI18n();
  const navigate = useNavigate();
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  const l = t.landing;
  const heroMobileSrc =
    locale === "en" ? "/landing/workspace-mobile-en.png" : "/landing/workspace-mobile.png";
  const heroDesktopSrc =
    locale === "en" ? "/landing/workspace-desktop-en.png" : "/landing/workspace-desktop.png";
  const productAspectSrc =
    locale === "en"
      ? "/landing/target-platform-aspect-ratio-en.png"
      : "/landing/target-platform-aspect-ratio.png";

  const handleStartClipping = () => {
    if (user) {
      navigate({ to: "/app" });
    } else {
      openAuthModal("signin");
    }
  };

  const handleOpenAuth = (mode: "signin" | "register" = "signin") => {
    openAuthModal(mode);
    setMobileNavOpen(false);
  };

  return (
    <div className="landing-page">
      <header className="site-header">
        <Link className="wordmark" to="/" aria-label={l.brandAria}>
          <BrandWordmark label={l.brandName} />
        </Link>

        <nav className="desktop-nav" aria-label={l.navAria}>
          <a href="#fitur">{l.navFeatures}</a>
          <a href="#cara-kerja">{l.navHowItWorks}</a>
          <a href="#faq">{l.navFaq}</a>
        </nav>

        <div className="header-actions">
          <button
            onClick={toggleLocale}
            className="lang-toggle"
            type="button"
            title={locale === "id" ? "Switch to English" : "Ganti ke Bahasa Indonesia"}
            aria-label={locale === "id" ? "Switch to English" : "Ganti ke Bahasa Indonesia"}
          >
            <span className="material-symbols-outlined lang-toggle-icon">translate</span>
            <span>{locale.toUpperCase()}</span>
          </button>
          {user ? (
            <Link className="text-link" to="/app">
              {l.hello} <strong>{user.display_name || user.username}</strong>
            </Link>
          ) : (
            <button className="text-link" type="button" onClick={() => handleOpenAuth("signin")}>
              {l.signIn}
            </button>
          )}
          <button className="button button-small" type="button" onClick={handleStartClipping}>
            {user ? l.openWorkspace : l.startClipping} <span aria-hidden="true">↗</span>
          </button>
        </div>

        <button
          className="menu-toggle"
          type="button"
          aria-expanded={mobileNavOpen}
          aria-controls="mobile-nav"
          aria-label={l.openNavAria}
          onClick={() => setMobileNavOpen((v) => !v)}
        >
          <span></span>
          <span></span>
        </button>

        <nav
          id="mobile-nav"
          className={`mobile-nav ${mobileNavOpen ? "open" : ""}`}
          aria-label={l.mobileNavAria}
        >
          <a href="#fitur" onClick={() => setMobileNavOpen(false)}>
            {l.navFeatures}
          </a>
          <a href="#cara-kerja" onClick={() => setMobileNavOpen(false)}>
            {l.navHowItWorks}
          </a>
          <a href="#faq" onClick={() => setMobileNavOpen(false)}>
            {l.navFaq}
          </a>
          <button
            onClick={toggleLocale}
            className="text-link flex items-center gap-1.5 py-1 text-left"
            type="button"
          >
            <span className="material-symbols-outlined text-[16px] text-[#6750a4]">translate</span>
            <span>
              {l.languageLabel}: <strong>{locale === "id" ? "Bahasa Indonesia" : "English"}</strong>
            </span>
          </button>
          {user ? (
            <span className="text-sm text-[#494551]">
              {l.hello} <strong>@{user.username}</strong>
            </span>
          ) : (
            <button className="text-link" type="button" onClick={() => handleOpenAuth("signin")}>
              {l.signIn}
            </button>
          )}
          <button
            className="button"
            type="button"
            onClick={() => {
              setMobileNavOpen(false);
              handleStartClipping();
            }}
          >
            {user ? l.openWorkspace : l.startClipping} <span aria-hidden="true">↗</span>
          </button>
        </nav>
      </header>

      <main>
        <section className="hero shell">
          <div className="hero-copy">
            <p className="eyebrow">
              <span className="eyebrow-dot"></span> {l.heroEyebrow}
            </p>
            <h1>
              {l.heroTitlePrefix}
              <br />
              <span>{l.heroTitleHighlight}</span> {l.heroTitleSuffix}
            </h1>
            <p className="hero-lede">{l.heroLede}</p>
            <div className="hero-actions">
              <button className="button button-large" type="button" onClick={handleStartClipping}>
                {l.startClipping} <span aria-hidden="true">↗</span>
              </button>
              <a className="watch-link" href="#cara-kerja">
                <span className="play-icon" aria-hidden="true">
                  ▶
                </span>{" "}
                {l.heroWatch}
              </a>
            </div>
            <p className="hero-note">
              <span aria-hidden="true">⌁</span> {l.heroNote}
            </p>
          </div>

          <div className="hero-visual" aria-label={l.heroVisualAria} role="img">
            <picture className="hero-screenshot">
              <source media="(max-width: 650px)" srcSet={heroMobileSrc} />
              <img src={heroDesktopSrc} alt={l.heroScreenshotAlt} />
            </picture>
            <div className="visual-glow"></div>
          </div>
        </section>

        <section className="proof-strip shell" aria-label={l.proofLabel}>
          <span>{l.proofLabel}</span>
          {l.proofTags.map((tag) => (
            <strong key={tag}>{tag}</strong>
          ))}
        </section>

        <section id="fitur" className="section shell">
          <div className="section-intro">
            <p className="eyebrow">{l.featuresEyebrow}</p>
            <h2>
              {l.featuresTitlePrefix}
              <br />
              <span>{l.featuresTitleHighlight}</span>
            </h2>
            <p>{l.featuresLede}</p>
          </div>
          <div className="feature-grid">
            <article className="feature-card feature-featured">
              <div className="feature-icon icon-violet">
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M4 5.5h16M4 12h10M4 18.5h16" />
                  <path d="m17 9 3 3-3 3" />
                </svg>
              </div>
              <div>
                <h3>{l.featuresCards[0].title}</h3>
                <p>{l.featuresCards[0].desc}</p>
              </div>
              <span className="feature-index">01</span>
            </article>
            <article className="feature-card">
              <div className="feature-icon icon-blue">
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <rect x="3.5" y="5" width="17" height="14" rx="2" />
                  <path d="m10 9 5 3-5 3z" />
                </svg>
              </div>
              <div>
                <h3>{l.featuresCards[1].title}</h3>
                <p>{l.featuresCards[1].desc}</p>
              </div>
              <span className="feature-index">02</span>
            </article>
            <article className="feature-card">
              <div className="feature-icon icon-orange">
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M5 7h14M5 12h9M5 17h14" />
                  <path d="M17 10v4M15 12h4" />
                </svg>
              </div>
              <div>
                <h3>{l.featuresCards[2].title}</h3>
                <p>{l.featuresCards[2].desc}</p>
              </div>
              <span className="feature-index">03</span>
            </article>
            <article className="feature-card">
              <div className="feature-icon icon-green">
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d="M5 7.5h14M5 12h14M5 16.5h9" />
                  <path d="m16 15 3 3 3-3M19 18v-6" />
                </svg>
              </div>
              <div>
                <h3>{l.featuresCards[3].title}</h3>
                <p>{l.featuresCards[3].desc}</p>
              </div>
              <span className="feature-index">04</span>
            </article>
          </div>
        </section>

        <section className="transform-section">
          <div className="shell">
            <div className="section-intro centered">
              <p className="eyebrow">{l.transformEyebrow}</p>
              <h2>
                {l.transformTitlePrefix} <span>{l.transformTitleHighlight}</span>
              </h2>
              <p>{l.transformLede}</p>
            </div>
            <div className="transform-flow">
              <div className="flow-source">
                <span className="flow-label">{l.transformSourceLabel}</span>
                <div className="flow-video">
                  <span className="flow-play">▶</span>
                  <div className="flow-bars">
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                    <i></i>
                  </div>
                </div>
                <b>{l.transformSourceDesc}</b>
              </div>
              <div className="flow-arrow">
                <span></span>
                <b>
                  {l.transformArrowLine1}
                  <br />
                  {l.transformArrowLine2}
                </b>
                <span></span>
              </div>
              <div className="flow-outputs">
                <span className="flow-label">{l.transformOutputsLabel}</span>
                <div className="output-row">
                  <div className="output-card output-one">
                    <small>01</small>
                    <b>{l.transformOutputs[0]}</b>
                    <em>9:16</em>
                  </div>
                  <div className="output-card output-two">
                    <small>02</small>
                    <b>{l.transformOutputs[1]}</b>
                    <em>9:16</em>
                  </div>
                  <div className="output-card output-three">
                    <small>03</small>
                    <b>{l.transformOutputs[2]}</b>
                    <em>9:16</em>
                  </div>
                </div>
                <b>{l.transformOutputsDesc}</b>
              </div>
            </div>
          </div>
        </section>

        <section id="cara-kerja" className="section shell steps-section">
          <div className="section-intro">
            <p className="eyebrow">{l.stepsEyebrow}</p>
            <h2>
              {l.stepsTitlePrefix}
              <br />
              <span>{l.stepsTitleHighlight}</span>
            </h2>
          </div>
          <div className="steps-grid">
            {l.stepsItems.map((step, idx) => (
              <article className="step" key={step.title}>
                <span className="step-number">0{idx + 1}</span>
                <div className="step-line"></div>
                <h3>{step.title}</h3>
                <p>{step.desc}</p>
              </article>
            ))}
          </div>
        </section>

        <section className="product-section">
          <div className="shell product-grid">
            <div className="product-copy">
              <p className="eyebrow">{l.productEyebrow}</p>
              <h2>
                {l.productTitlePrefix}
                <br />
                <span>{l.productTitleHighlight}</span>
              </h2>
              <p>{l.productLede}</p>
              <button className="button" type="button" onClick={handleStartClipping}>
                {l.openWorkspace} <span aria-hidden="true">↗</span>
              </button>
              <div className="product-list">
                {l.productBullets.map((b) => (
                  <span key={b}>✓ {b}</span>
                ))}
              </div>
            </div>
            <div className="product-window">
              <picture className="product-screenshot">
                <img src={productAspectSrc} alt={l.productImgAlt} />
              </picture>
            </div>
          </div>
        </section>

        <section id="faq" className="section shell faq-section">
          <div className="section-intro">
            <p className="eyebrow">{l.faqEyebrow}</p>
            <h2>
              {l.faqTitlePrefix}
              <br />
              <span>{l.faqTitleHighlight}</span>
            </h2>
          </div>
          <div className="faq-list">
            {l.faqItems.map((item, idx) => (
              <details key={item.q} open={idx === 0}>
                <summary>
                  {item.q}
                  <span>+</span>
                </summary>
                <p>{item.a}</p>
              </details>
            ))}
          </div>
        </section>

        <section className="final-cta shell">
          <div>
            <p className="eyebrow">{l.finalEyebrow}</p>
            <h2>
              {l.finalTitlePrefix}
              <br />
              <span>{l.finalTitleHighlight}</span>
            </h2>
            <p>{l.finalLede}</p>
          </div>
          <button className="button button-large" type="button" onClick={handleStartClipping}>
            {l.startClipping} <span aria-hidden="true">↗</span>
          </button>
        </section>
      </main>

      <footer className="site-footer shell">
        <Link className="wordmark" to="/" aria-label={l.brandAria}>
          <BrandWordmark label={l.brandName} />
        </Link>
        <p>{l.footerTagline}</p>
        <div>
          <a href="#fitur">{l.navFeatures}</a>
          <a href="#cara-kerja">{l.navHowItWorks}</a>
          <a href="#faq">{l.navFaq}</a>
          {user ? (
            <Link to="/app">{l.footerWorkspace}</Link>
          ) : (
            <button className="text-link" type="button" onClick={() => handleOpenAuth("signin")}>
              {l.signIn}
            </button>
          )}
          <Link to="/app">{l.footerOpenApp}</Link>
        </div>
        <small>{l.footerCopyright}</small>
      </footer>
    </div>
  );
}
