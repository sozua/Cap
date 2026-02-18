import type { RouteSectionProps } from "@solidjs/router";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type as ostype } from "@tauri-apps/plugin-os";
import { cx } from "cva";
import { onCleanup, onMount, type ParentProps, Suspense } from "solid-js";

import { AbsoluteInsetLoader } from "~/components/Loader";
import CaptionControlsMacOS from "~/components/titlebar/controls/CaptionControlsMacOS";
import CaptionControlsWindows11 from "~/components/titlebar/controls/CaptionControlsWindows11";
import { initializeTitlebar } from "~/utils/titlebar-state";
import {
	useWindowChromeContext,
	WindowChromeContext,
} from "./(window-chrome)/Context";

export default function (props: RouteSectionProps) {
	let unlistenResize: UnlistenFn | undefined;

	onMount(async () => {
		unlistenResize = await initializeTitlebar();
		const capContext = (window as any).__CAP__;
		const hasInitialTargetMode = capContext?.initialTargetMode != null;
		if (location.pathname === "/" && !hasInitialTargetMode)
			getCurrentWindow().show();
	});

	onCleanup(() => {
		unlistenResize?.();
	});

	const isMacOS = ostype() === "macos";

	return (
		<WindowChromeContext>
			<div
				class={cx(
					"flex overflow-hidden flex-col w-screen h-screen max-h-screen divide-y divide-gray-5 bg-gray-1",
					isMacOS && "rounded-[16px]",
				)}
			>
				<Header />

				<Suspense fallback={<AbsoluteInsetLoader />}>
					<Inner>
						<Suspense>{props.children}</Suspense>
					</Inner>
				</Suspense>
			</div>
		</WindowChromeContext>
	);
}

function Header() {
	const ctx = useWindowChromeContext()!;

	const os = ostype();
	const isWindows = os === "windows";
	const isMacOS = os === "macos";

	return (
		<header
			class={cx(
				"flex items-center space-x-1 h-9 select-none shrink-0 bg-gray-2",
				isWindows ? "flex-row" : "flex-row-reverse",
				isMacOS && "pl-[4.2rem]",
			)}
			data-tauri-drag-region
		>
			{ctx.state()?.items}
			{isWindows && <CaptionControlsWindows11 class="!ml-auto" />}
			{isMacOS && (
				<CaptionControlsMacOS
					class="!mr-auto ml-3"
					showMinimize={false}
					showZoom={false}
				/>
			)}
		</header>
	);
}

function Inner(props: ParentProps) {
	onMount(() => {
		if (location.pathname !== "/") getCurrentWindow().show();
	});

	return (
		<div class="flex overflow-y-hidden flex-col flex-1 animate-in fade-in">
			{props.children}
		</div>
	);
}
