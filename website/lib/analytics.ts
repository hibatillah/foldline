import posthog from "posthog-js";

/** Names of the events the site sends on purpose; autocapture covers every other click. */
export type SiteEvent = "download_clicked" | "github_clicked" | "docs_clicked";

/** Where on the site a tracked button sits, sent as the `placement` property of every named event. */
export const PLACEMENTS = [
	"nav",
	"hero",
	"final",
	"page_detail",
	"footer",
	"extend",
	"states",
	"proof",
	"feedback",
	"releases",
	"releases_signing",
	"download_page",
	"not_found",
] as const;

export type Placement = (typeof PLACEMENTS)[number];

/** The query key a Download button adds to `/download`, so the download it starts names that button. */
export const DOWNLOAD_FROM_KEY = "from";

/** The placement a `from` value names, or null for a missing or unknown value. */
export function placementFrom(value: string | null): Placement | null {
	return PLACEMENTS.find((placement) => placement === value) ?? null;
}

/** Sends one named event; does nothing while analytics is off (no key). */
export function trackEvent(
	name: SiteEvent,
	properties?: Record<string, string | number | boolean>,
) {
	if (typeof window === "undefined" || !posthog.__loaded) return;
	posthog.capture(name, properties);
}
