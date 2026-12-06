<script lang="ts">
	// Returpost (docs/moduler/fakturering.md, avsnitt 9): en handskanner skriver koden i fältet och
	// trycker Enter, eller så läser kameran koden (webbläsarens streckkodsläsare, där den finns).
	// Varje brev registreras direkt med ett pip och kan ångras.
	import { ApiError, fmtDateTime } from '#lib/api/client.ts';
	import { returns, scanReturn, undoReturn, type ReturnScan } from './api.ts';

	let code = $state('');
	let list = $state<ReturnScan[]>([]);
	let error = $state<string | null>(null);
	let input = $state<HTMLInputElement | null>(null);
	let video = $state<HTMLVideoElement | null>(null);
	let camera = $state(false);
	let stream: MediaStream | null = null;
	const hasDetector = typeof window !== 'undefined' && 'BarcodeDetector' in window;

	$effect(() => {
		returns()
			.then((r) => (list = r))
			.catch(() => {});
		return () => stopCamera();
	});

	function beep(ok: boolean) {
		try {
			const ctx = new AudioContext();
			const o = ctx.createOscillator();
			o.frequency.value = ok ? 880 : 220;
			o.connect(ctx.destination);
			o.start();
			o.stop(ctx.currentTime + 0.12);
		} catch {
			// Ljud är inte nödvändigt.
		}
	}

	async function register(raw: string) {
		const c = raw.trim();
		if (!c) return;
		error = null;
		try {
			const r = await scanReturn(c);
			beep(!r.already);
			list = [r, ...list.filter((x) => x.id !== r.id)];
			if (r.already) error = `${r.member}: redan registrerad som returpost.`;
		} catch (e) {
			beep(false);
			error = e instanceof ApiError && e.status === 404 ? 'Fakturan hittas inte.' : e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e);
		}
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		const c = code;
		code = '';
		await register(c);
		input?.focus();
	}

	async function undo(r: ReturnScan) {
		try {
			await undoReturn(r.id);
			list = list.filter((x) => x.id !== r.id);
		} catch (e) {
			error = String(e);
		}
	}

	async function startCamera() {
		error = null;
		try {
			stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' } });
			camera = true;
			await new Promise((r) => requestAnimationFrame(r));
			if (!video) return;
			video.srcObject = stream;
			await video.play();
			// @ts-expect-error BarcodeDetector finns inte i alla webbläsares typer.
			const detector = new window.BarcodeDetector({ formats: ['qr_code'] });
			let last = '';
			const tick = async () => {
				if (!camera || !video) return;
				try {
					const found = await detector.detect(video);
					const value = found[0]?.rawValue as string | undefined;
					if (value && value !== last) {
						last = value;
						await register(value);
					}
				} catch {
					// Nästa bild.
				}
				setTimeout(tick, 250);
			};
			tick();
		} catch {
			error = 'Kameran kunde inte startas.';
			stopCamera();
		}
	}

	function stopCamera() {
		camera = false;
		stream?.getTracks().forEach((t) => t.stop());
		stream = null;
	}
</script>

<section class="card">
	<h2>Returpost</h2>
	<p class="muted">
		Skanna returkoden i kuvertets fönster (eller betal-QR:en eller OCR-numret i brevet). Fakturan markeras som returnerad och
		adressen som felaktig, så att kåren ser det och nästa faktura går med e-post.
	</p>
	<form class="row" onsubmit={submit}>
		<!-- svelte-ignore a11y_autofocus -->
		<input class="input mono grow" bind:this={input} bind:value={code} placeholder="SN2R:… eller OCR" autofocus aria-label="Kod" />
		<button class="btn primary">Registrera</button>
		{#if hasDetector}
			{#if camera}<button type="button" class="btn" onclick={stopCamera}>Stoppa kameran</button>
			{:else}<button type="button" class="btn" onclick={startCamera}>📷 Kamera</button>{/if}
		{/if}
	</form>
	{#if camera}<video bind:this={video} muted playsinline></video>{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
	{#if list.length}
		<ul class="scans" aria-live="polite">
			{#each list as r (r.id)}
				<li>
					<span>
						<strong>{r.member}</strong> <span class="muted small">({r.group_name})</span><br />
						<span class="small">{r.payer_name} · {r.address_text || 'adress saknas'} · {fmtDateTime(r.scanned_at)}</span>
					</span>
					<button class="btn ghost small" onclick={() => undo(r)}>Ångra</button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	h2 {
		margin-top: 0;
	}
	.row {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.grow {
		flex: 1;
		min-width: 200px;
	}
	video {
		width: 100%;
		max-width: 360px;
		margin-top: var(--space-2);
		border-radius: var(--radius-control);
	}
	.scans {
		list-style: none;
		padding: 0;
		margin: var(--space-3) 0 0;
	}
	.scans li {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 6px 0;
		border-bottom: 1px solid var(--border);
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
