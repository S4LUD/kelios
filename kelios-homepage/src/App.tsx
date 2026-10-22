import { useState } from 'react'
import type { ReactNode } from 'react'
import './App.css'
import { latestReleaseUrl, releaseVersion } from './release'

const windowsDownload = import.meta.env.VITE_WINDOWS_DOWNLOAD_URL?.trim()
  || latestReleaseUrl
const requiresGitHubAccess = !import.meta.env.VITE_WINDOWS_DOWNLOAD_URL?.trim()

type IconName = 'windows' | 'apple' | 'arrow' | 'record' | 'timeline' | 'frame' | 'camera' | 'audio' | 'cursor' | 'check'

function Icon({ name, className = '' }: { name: IconName; className?: string }) {
  const paths: Record<Exclude<IconName, 'windows' | 'apple'>, ReactNode> = {
    arrow: <path d="M5 12h14M13 6l6 6-6 6" />,
    record: <><rect x="3" y="4" width="18" height="13" rx="3" /><path d="M8 21h8m-4-4v4" /><circle cx="12" cy="10.5" r="2.5" /></>,
    timeline: <><path d="M7 3v18M3 7h18M3 17h18" /><rect x="10" y="10" width="10" height="4" rx="1" /></>,
    frame: <><path d="M8 3H5a2 2 0 0 0-2 2v3m13-5h3a2 2 0 0 1 2 2v3M3 16v3a2 2 0 0 0 2 2h3m8 0h3a2 2 0 0 0 2-2v-3" /><rect x="8" y="6" width="8" height="12" rx="2" /></>,
    camera: <><rect x="3" y="5" width="13" height="14" rx="3" /><path d="m16 10 5-3v10l-5-3" /></>,
    audio: <path d="M4 10v4m4-8v12m4-15v18m4-15v12m4-8v4" />,
    cursor: <><path d="m5 3 14 10-7 1-3 7L5 3Z" /><path d="m14 16 4 4" /></>,
    check: <path d="m5 12 4 4L19 6" />,
  }
  return (
    <svg className={`icon ${className}`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {name === 'windows' ? <path fill="currentColor" stroke="none" d="M3 4.5 11 3.4v8.1H3Zm9-1.2L21 2v9.5h-9ZM3 12.5h8v8.1l-8-1.1Zm9 0h9V22l-9-1.3Z" />
        : name === 'apple' ? <path fill="currentColor" stroke="none" d="M16.6 1.8c.1 1.3-.4 2.5-1.2 3.4-.8.9-1.9 1.4-3 1.3-.2-1.2.4-2.5 1.2-3.3.8-.8 2-1.4 3-1.4ZM20 17.4c-.5 1.2-.8 1.8-1.5 2.8-.9 1.3-2.1 2.9-3.6 2.9-1.3 0-1.7-.9-3.5-.9s-2.3.9-3.5.9c-1.5.1-2.7-1.5-3.6-2.8-2.5-3.6-2.8-7.9-1.3-10.2 1.1-1.6 2.8-2.5 4.4-2.5 1.5 0 2.5.9 3.8.9s2.1-.9 3.8-.9c1.4 0 2.9.8 4 2.1-3.5 1.9-2.9 6.6 1 7.7Z" />
          : paths[name]}
    </svg>
  )
}

function Brand() {
  return <a className="brand" href="#top" aria-label="Kelios home"><img src="/kelios.svg" width="34" height="34" alt="" /><span>kelios<span className="brand-dot">.</span></span></a>
}

function DownloadButtons() {
  return <div className="download-buttons">
    <a className="button button-primary" href={windowsDownload}><Icon name="windows" /><span>Download for Windows</span><Icon name="arrow" /></a>
    <button className="button button-mac" type="button" disabled><Icon name="apple" /><span>macOS</span><span className="soon-badge">Coming soon</span></button>
  </div>
}

const workflow = [
  { label: 'Record', icon: 'record', number: '01', title: 'Press record. Be yourself.', text: 'Capture your screen, a window, or just the part that matters. Bring your camera and microphone along for a more personal walkthrough.', bullets: ['Screen, camera, and audio together', 'Camera backgrounds and appearance', 'Floating controls that stay out of your way'] },
  { label: 'Edit', icon: 'timeline', number: '02', title: 'Keep the good parts.', text: 'Turn your take into something worth watching. Trim the pauses, arrange your clips, and bring it together with transitions, captions, and your own audio.', bullets: ['Multi-track video and audio editing', 'Filters, transitions, text, and shapes', 'Captions and camera controls'] },
  { label: 'Frame', icon: 'frame', number: '03', title: 'Make room for every format.', text: 'Go from a desktop walkthrough to a portrait-ready video. Choose your canvas, crop with intention, and keep the action in view.', bullets: ['Landscape, square, and portrait canvases', 'Camera-top and camera-bottom layouts', 'Mouse and typing activity framing'] },
] as const

const features: { icon: IconName; title: string; text: string }[] = [
  { icon: 'cursor', title: 'Let the action lead.', text: 'Smart framing follows recorded mouse and typing activity, so your viewers can focus on what matters.' },
  { icon: 'camera', title: 'Make it feel like you.', text: 'Fine-tune your camera with backgrounds, filters, picture adjustments, and content zoom.' },
  { icon: 'audio', title: 'Give your story a voice.', text: 'Create offline English narration with Kokoro, or choose VoxCPM2 for multilingual speech, voice design, and permission-based cloning. Voice engines are optional downloads.' },
]

// Selected workflows, not an exhaustive feature list or unqualified minimum spec.
const featureRequirements: { icon: IconName; title: string; label: string; detail: string }[] = [
  { icon: 'record', title: 'Recording & editing', label: 'Workload-dependent', detail: 'Resolution, frame rate, effects, and source codecs all affect performance. Higher-resolution recordings and layered timelines need more processing power, memory, and storage. Lower capture or export settings if playback is not smooth.' },
  { icon: 'cursor', title: 'Smart activity framing', label: 'Kelios recordings', detail: 'Automatic framing needs mouse and typing metadata from a Kelios recording. Imported videos do not contain that data; position and frame them manually instead.' },
  { icon: 'camera', title: 'Camera appearance', label: 'Extra processing', detail: 'Background blur and replacement add processing work while the camera is running. Hair edges and fast movement can show artifacts. Turn effects off if your device struggles to keep up.' },
  { icon: 'audio', title: 'Kokoro · English voiceover', label: 'Lighter speech engine', detail: 'An optional download for offline English narration. Lighter than VoxCPM2, but generation speed still depends on your CPU and available memory. It is not the multilingual or voice-cloning engine.' },
  { icon: 'audio', title: 'VoxCPM2 · Multilingual & cloning', label: 'Most demanding', detail: 'The model alone is about 5 GB, plus its runtime and temporary installation space. The current downloadable Windows pack runs on CPU, not your GPU. Expect high memory use and generation that can take several minutes or longer, especially for long scripts and cloning. Voice similarity, pronunciation, and expression vary; review the result.' },
]

const hardwareProfiles = [
  { name: 'Kelios', summary: 'Screen recording & everyday editing', rows: [
    ['System', 'Windows x64; Windows 11 is the tested environment.'],
    ['Processor', 'Recent 4-core Intel or AMD x64 CPU, or better.'],
    ['Memory', '16 GB RAM recommended for the editor and other open apps.'],
    ['Graphics', 'Windows-compatible GPU with current drivers. Hardware encoding depends on the GPU and driver.'],
    ['Storage', 'SSD with 10 GB free working space, plus room for recordings, imported media, and exports.'],
  ], note: 'A planning target for everyday 1080p work, not a 4K/60 fps guarantee. Voice engines are separate and optional.' },
  { name: 'Kokoro', summary: 'Lighter, offline English narration', rows: [
    ['System', 'Kelios on Windows x64, plus the Kokoro pack.'],
    ['Processor', 'Recent 4-core Intel or AMD x64 CPU, or better.'],
    ['Memory', '16 GB total system RAM recommended when using speech alongside the editor.'],
    ['Graphics', 'No dedicated GPU needed for this CPU voice engine.'],
    ['Storage', 'Reserve an extra 5 GB free on an SSD for the pack, download cache, and installation.'],
  ], note: 'Use this for English narration when you do not need multilingual speech or cloning. Short samples are the best way to check speed on your device.' },
  { name: 'VoxCPM2', summary: 'Multilingual speech, voice design & cloning', rows: [
    ['System', 'Kelios on Windows x64, plus the VoxCPM2 pack.'],
    ['Processor', 'Recent 8-core x64 CPU recommended. Tested with AMD Ryzen 7 5700G.'],
    ['Memory', '32 GB RAM or more recommended. Other apps and longer jobs need additional headroom.'],
    ['Graphics', 'The current Windows pack is CPU-only. A dedicated GPU does not accelerate it.'],
    ['Storage', 'Reserve an extra 25 GB free on an SSD for the approximately 5.7 GB installed pack, download cache, staging, and update headroom.'],
  ], note: 'Slow, memory-intensive CPU generation. Several minutes or longer can be normal; these specs do not promise real-time speech or a fixed completion time.' },
] as const

const questions = [
  ['What can I create with Kelios?', 'Product demos, tutorials, walkthroughs, presentations, and short-form videos. Record your screen and camera, then refine your take in the built-in editor.'],
  ['Is Kelios available for Mac?', 'Not yet. The Windows release is available now; macOS support is in development. The Mac download will stay unavailable until it is ready.'],
  ['Can I use my own video, audio, and images?', 'Yes. Bring your media into the editor and combine it with your recordings. Playback and import support depend on the file’s media format and codec.'],
  ['Does activity framing work with any video?', 'Activity framing uses interaction metadata captured in Kelios recordings. A regular imported video does not contain that metadata; you can still frame and position it manually.'],
  ['Do I need to download the voice engines?', 'Only if you want to use them. Install the engine you choose inside Kelios; the large models are not part of the base installer. Internet access is needed for the download, then speech generation runs locally. All features are available without a license.'],
  ['Will VoxCPM2 use my graphics card?', 'Not with the current downloadable Windows pack: it uses CPU inference. A dedicated GPU alone will not speed up this pack. Long scripts and cloning can take several minutes or longer and use substantial memory.'],
  ['Where do I download the Windows app?', requiresGitHubAccess
    ? 'Use the Windows download button to open the latest GitHub release. While the repository is private, access to that repository is required to download it.'
    : 'Use the Windows download button on this page to get the Windows x64 installer. The macOS version is still in development.'],
]

function App() {
  const [activeStep, setActiveStep] = useState(0)
  const step = workflow[activeStep]
  return (
    <>
      <a className="skip-link" href="#main">Skip to content</a>
      <header className="site-header"><div className="container nav-inner"><Brand /><nav aria-label="Main navigation"><a href="#workflow">How it works</a><a href="#features">Features</a><a href="#requirements">Requirements</a><a href="#faq">FAQ</a></nav><a className="button nav-download" href="#download">Get Kelios <Icon name="arrow" /></a></div></header>
      <main id="main">
        <section className="hero" id="top" aria-labelledby="hero-title">
          <div className="container hero-content">
          <div className="release-pill"><span className="status-dot" /> Meet Kelios <span className="pill-divider" /> Your recording, reimagined</div>
          <h1 id="hero-title">Your screen.<br /><span>Your story.</span></h1>
          <p className="hero-description">Record the moment. Shape the story.<br className="desktop-break" /> A screen recorder and video editor that brings it all together.</p>
          <DownloadButtons /><p className="platform-note">Available for Windows <span aria-hidden="true">·</span> macOS is on the way</p>
          <div className="hero-showcase"><div className="showcase-surface hero-placeholder" role="img" aria-label="Reserved space for a Kelios editor screenshot" /></div>
          <div className="showcase-caption"><span>ONE WORKSPACE. FROM FIRST TAKE TO FINAL CUT.</span><span className="caption-details">Record <span>→</span> Edit <span>→</span> Export</span></div>
          </div>
        </section>
        <section className="tool-strip container" aria-label="Selected Kelios tools"><span>A few tools for<br /><strong>your next story.</strong></span><div><Icon name="record" /> Screen recording</div><div><Icon name="camera" /> Camera & audio</div><div><Icon name="timeline" /> Timeline editing</div><div><Icon name="frame" /> Portrait-ready</div></section>
        <section className="workflow-section container section-space" id="workflow" aria-labelledby="workflow-title">
          <div className="section-heading"><div><p className="eyebrow">LESS FRICTION. MORE CREATING.</p><h2 id="workflow-title">From “let me show you”<br />to ready to share.</h2></div><p>Stay in your flow. Your recording and<br className="desktop-break" /> editing tools are already in the same place.</p></div>
          <div className="workflow-layout"><div className="workflow-copy">
            <div className="step-switch" aria-label="Explore the workflow">{workflow.map((item, index) => <button type="button" key={item.label} className={activeStep === index ? 'active' : ''} aria-pressed={activeStep === index} aria-controls="workflow-panel" onClick={() => setActiveStep(index)}><Icon name={item.icon} />{item.label}</button>)}</div>
            <div id="workflow-panel" className="step-content" aria-live="polite" aria-atomic="true"><span className="step-number">/ {step.number}</span><h3>{step.title}</h3><p>{step.text}</p><ul>{step.bullets.map(bullet => <li key={bullet}><Icon name="check" />{bullet}</li>)}</ul></div>
          </div><div className="workflow-visual"><div className="showcase-surface workflow-placeholder" role="img" aria-label={`Reserved space for a Kelios ${step.label.toLowerCase()} screenshot`} /><p>{step.label === 'Record' ? 'A good video starts with a simple recording.' : step.label === 'Edit' ? 'Your clips, your pace, your finishing touches.' : 'The right frame for the story you’re telling.'}</p></div></div>
        </section>
        <section className="features-section section-space" id="features" aria-labelledby="features-title"><div className="container"><p className="eyebrow">THOUGHTFUL TOOLS. NOT EXTRA STEPS.</p><h2 id="features-title">A little more polish.<br />A lot more you.</h2>
          <div className="feature-list">{features.map((feature, index) => <article key={feature.title}><div className="feature-icon"><Icon name={feature.icon} /></div><span className="feature-index">0{index + 1}</span><h3>{feature.title}</h3><p>{feature.text}</p></article>)}</div>
          <div className="portrait-feature"><div className="portrait-copy"><span className="small-label">BUILT FOR THE NEXT FORMAT</span><h3>Big ideas.<br />Meet the small screen.</h3><p>Give your walkthrough a second life as a reel, a vertical tutorial, or a quick update. Change your canvas, arrange your camera, and keep the important part in frame.</p><div className="format-list" aria-label="Supported canvas aspect ratios"><span>16:9</span><span>1:1</span><span className="selected">9:16</span></div><a className="text-link" href="#download">Find your frame <Icon name="arrow" /></a></div><div className="portrait-visual"><div className="showcase-surface portrait-placeholder" role="img" aria-label="Reserved space for a portrait Kelios video screenshot" /></div></div>
        </div></section>
        <section className="container section-space requirements-section" id="requirements" aria-labelledby="requirements-title">
          <div className="section-heading"><div><p className="eyebrow">THE RIGHT EXPECTATIONS. BEFORE YOU START.</p><h2 id="requirements-title">Your tools.<br />Your hardware. Your pace.</h2></div><p>These are selected highlights, not every Kelios feature.<br className="desktop-break" /> Here’s what can affect the experience.</p></div>
          <div className="requirements-platform"><span className="small-label">BEFORE YOU DOWNLOAD</span><p>Windows x64 is available now. macOS is coming soon; the notes below describe the current Windows experience, not a promise of Mac feature parity.</p></div>
          <div className="hardware-heading"><h3 id="hardware-title">Choose the hardware for your workflow.</h3><p id="hardware-caveat">Recommended planning targets, not certified minimum requirements. Low-spec devices have not been fully qualified. RAM figures are total system memory; voice-pack storage is extra to Kelios and your media.</p></div>
          <div className="hardware-profiles" aria-labelledby="hardware-title" aria-describedby="hardware-caveat">{hardwareProfiles.map((profile) => <article className="hardware-profile" key={profile.name}>
            <header><span className="small-label">RECOMMENDED TARGET</span><h4>{profile.name}</h4><p>{profile.summary}</p></header>
            <dl>{profile.rows.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
            <p className="hardware-profile-note">{profile.note}</p>
          </article>)}</div>
          <p className="hardware-evidence"><strong>VoxCPM2 test reference:</strong> Windows 11, Ryzen 7 5700G, approximately 28 GiB usable RAM. The standalone CPU worker used roughly 11 GiB of physical memory and 16 GiB of committed memory in a local smoke test. This is one measured device, not a minimum-spec certification. Committed memory is not the same as physical RAM. Internet is required to download packs; generation then runs offline.</p>
          <div className="requirements-list">{featureRequirements.map((feature) => <article className="requirement-row" key={feature.title}>
            <div className="requirement-name"><Icon name={feature.icon} /><h3>{feature.title}</h3><span className="requirement-label">{feature.label}</span></div><p>{feature.detail}</p>
          </article>)}</div>
          <aside className="requirements-note" aria-label="Hardware and voiceover guidance"><strong>Offline doesn’t mean instant.</strong><p>Available RAM, CPU speed, free disk space, and other running apps matter. There is no single hardware specification that guarantees smooth performance for every workflow. Download only the speech engines you need, try a short sample first, and leave extra disk space for downloading and installing packs. You can keep recording and editing without installing a voice engine.</p></aside>
        </section>
        <section className="container section-space faq-section" id="faq" aria-labelledby="faq-title"><div><p className="eyebrow">GOOD QUESTIONS.</p><h2 id="faq-title">A few things<br />you might wonder.</h2><p className="faq-intro">A little clarity before your first take.</p></div><div className="faq-list">{questions.map(([question, answer]) => <details key={question}><summary>{question}<span className="faq-plus" aria-hidden="true" /></summary><p>{answer}</p></details>)}</div></section>
        <section className="container download-section" id="download" aria-labelledby="download-title"><div className="download-card"><div className="download-topline"><img src="/kelios.svg" width="44" height="44" alt="" /><span className="small-label">YOUR NEXT VIDEO STARTS HERE</span></div><h2 id="download-title">Something to show?<br /><span>Make it Kelios.</span></h2><p>Go from an idea on your screen to a video worth sharing.</p><DownloadButtons /><p className="download-meta">Windows x64 <span>·</span> v{releaseVersion}{requiresGitHubAccess && <><span>·</span> GitHub repository access required</>}</p></div></section>
      </main>
      <footer className="container site-footer"><div><Brand /><p>Record. Refine. Make it yours.</p></div><nav aria-label="Footer navigation"><a href="#features">Features</a><a href="#requirements">Requirements</a><a href="#faq">FAQ</a><a href="#download">Download</a><a href="#top">Back to top ↑</a></nav><span className="copyright">© {new Date().getFullYear()} Kelios</span></footer>
    </>
  )
}

export default App
