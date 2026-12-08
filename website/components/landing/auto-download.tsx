"use client";

import { useEffect } from "react";

import { DOWNLOAD_FROM_KEY, placementFrom, trackEvent } from "@/lib/analytics";

const DOWNLOAD_ROUTE = "/api/download";
const START_DELAY_MILLISECONDS = 1200;

/** Starts the installer download a moment after the page opens, so the warnings are read first. */
export function AutoDownload() {
	useEffect(() => {
		const url = new URL(window.location.href);
		// The Download button that opened this page; "direct" for a typed or shared link.
		const placement = placementFrom(url.searchParams.get(DOWNLOAD_FROM_KEY)) ?? "direct";
		if (url.searchParams.has(DOWNLOAD_FROM_KEY)) {
			url.searchParams.delete(DOWNLOAD_FROM_KEY);
			window.history.replaceState(window.history.state, "", url);
		}
		const timer = window.setTimeout(() => {
			trackEvent("download_clicked", { channel: "github", placement });
			window.location.assign(DOWNLOAD_ROUTE);
		}, START_DELAY_MILLISECONDS);
		return () => window.clearTimeout(timer);
	}, []);

	return null;
}
