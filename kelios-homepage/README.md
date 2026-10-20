# Kelios homepage

React/TypeScript landing page using the Kelios desktop palette, typography stack,
and existing logo. Showcase containers deliberately contain no image, text, or
demo UI. No remote images, fonts, analytics, or additional UI libraries are used.

## Local development

Run `bun install` if dependencies are missing, then `bun run dev` in this folder.
`bun run test` checks the rendered page without a browser or network listener.
`bun run build` type-checks and creates the static website in `dist/`.
These commands do not build or launch the desktop application.

## Downloads and availability

Windows buttons default to the latest GitHub release. That repository is
currently private, so the page explains that repository access is required.
Set `VITE_WINDOWS_DOWNLOAD_URL` to a public HTTPS installer or download-page URL
before a public launch; see `.env.example`. Vite configuration is public client
data: never place tokens or credentials there. Restart the dev server or rebuild
the website after changing build-time environment variables.

Release metadata is centralized in `src/release.ts`. Its version must match
the desktop candidate and homepage package version. Do not deploy a newly
bumped homepage version until the corresponding installer release is published.

Both macOS buttons are deliberately disabled and show a Coming soon badge.
There is no fabricated Mac download or promised availability date.

## Showcase images

The three empty `.showcase-surface` elements in `src/App.tsx` reserve space for
the editor, active workflow step, and portrait output. Add approved screenshots
there later and supply appropriate alternative text. The only current image is
`public/kelios.svg`, adapted from the existing app logo in `assets/kelios_main.svg`.

## Deployment

Serve `dist/` from a static HTTPS host. No hosting or deployment was configured
by this implementation. Browser-based visual and interaction checks at desktop
and mobile sizes remain required before public launch.
