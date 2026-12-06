<script lang="ts">
	// Kartan med steg, vägar och scoutens pjäs. Bakgrunden visas som en bild (<image>), så att
	// skript i en SVG från databasen aldrig körs.
	import type { ProgramMap } from './api.ts';

	export type StepState = 'done' | 'pending' | 'open' | 'locked';

	let {
		map,
		states,
		counts,
		piece = null,
		selected = null,
		onselect
	}: {
		map: ProgramMap;
		states: Record<string, StepState>;
		/** Text på varje steg, t.ex. "7/15" i avdelningens vy. */
		counts?: Record<string, string>;
		piece?: string | null;
		selected?: string | null;
		onselect?: (stepId: string) => void;
	} = $props();

	const background = $derived(`data:image/svg+xml;charset=utf-8,${encodeURIComponent(map.background_svg)}`);
	const byId = $derived(Object.fromEntries(map.steps.map((s) => [s.id, s])));
	const colors = $derived(Object.fromEntries(map.badges.map((b) => [b.id, b.color])));
	const color = (badgeId?: string | null) => (badgeId ? colors[badgeId] : undefined) ?? '#546e7a';
	const stateLabel: Record<StepState, string> = {
		done: 'klart',
		pending: 'väntar på godkännande',
		open: 'nästa möjliga',
		locked: 'inte öppet än'
	};
	const pieceStep = $derived(piece ? byId[piece] : undefined);

	function key(e: KeyboardEvent, id: string) {
		if (e.key === 'Enter' || e.key === ' ') {
			e.preventDefault();
			onselect?.(id);
		}
	}
</script>

<svg class="map" viewBox="0 0 {map.width} {map.height}" role="group" aria-label="Karta: {map.name}">
	<image href={background} width={map.width} height={map.height} />
	{#each map.paths as p (p.from + p.to)}
		{@const a = byId[p.from]}
		{@const b = byId[p.to]}
		{#if a && b}
			<line
				x1={a.x}
				y1={a.y}
				x2={b.x}
				y2={b.y}
				class="path"
				class:walked={states[p.from] === 'done' && states[p.to] === 'done'}
				class:reachable={states[p.from] === 'done' && states[p.to] !== 'done'}
			/>
		{/if}
	{/each}
	{#each map.steps as s (s.id)}
		{@const st = states[s.id] ?? 'locked'}
		<g
			class="node {st}"
			class:selected={selected === s.id}
			transform="translate({s.x} {s.y})"
			role="button"
			tabindex="0"
			aria-label="{s.name}: {stateLabel[st]}{counts?.[s.id] ? `, ${counts[s.id]}` : ''}"
			aria-pressed={selected === s.id}
			onclick={() => onselect?.(s.id)}
			onkeydown={(e) => key(e, s.id)}
		>
			<title>{s.name}</title>
			{#if st === 'open'}<circle class="halo" r="30" stroke={color(s.badge_id)} />{/if}
			<circle class="dot" r="20" fill={st === 'done' ? color(s.badge_id) : '#ffffff'} stroke={color(s.badge_id)} />
			{#if st === 'done' && !counts}
				<path d="M-8 0 L-2 7 L9 -7" class="check" />
			{:else if st === 'pending' && !counts}
				<text class="mark" y="6" fill={color(s.badge_id)}>?</text>
			{/if}
			{#if counts?.[s.id]}<text class="count" y="5" fill={st === 'done' ? '#ffffff' : '#263238'}>{counts[s.id]}</text>{/if}
			<text class="label" y="40">{s.name}</text>
		</g>
	{/each}
	{#if pieceStep}
		<g class="piece" transform="translate({pieceStep.x + 16} {pieceStep.y - 30})" aria-hidden="true">
			<path d="M0 -22 a9 9 0 1 1 0.1 0 M-9 10 C-9 -4 9 -4 9 10 L13 20 L-13 20Z" />
		</g>
	{/if}
</svg>

<style>
	.map {
		width: 100%;
		height: auto;
		display: block;
		border-radius: var(--radius-control);
		background: #bfe0ee;
	}
	.path {
		stroke: #6d6a5f;
		stroke-width: 4;
		stroke-dasharray: 2 10;
		stroke-linecap: round;
		opacity: 0.55;
	}
	.path.reachable {
		opacity: 0.9;
		stroke-dasharray: 10 8;
	}
	.path.walked {
		stroke: #4e342e;
		stroke-dasharray: none;
		opacity: 0.85;
	}
	.node {
		cursor: pointer;
		outline: none;
	}
	.dot {
		stroke-width: 5;
	}
	.node.locked .dot {
		opacity: 0.55;
	}
	.node.locked .label {
		opacity: 0.6;
	}
	.halo {
		fill: none;
		stroke-width: 3;
		stroke-dasharray: 5 5;
		animation: spin 8s linear infinite;
	}
	@media (prefers-reduced-motion: reduce) {
		.halo {
			animation: none;
		}
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.node:hover .dot,
	.node:focus-visible .dot,
	.node.selected .dot {
		stroke: #102a33;
		stroke-width: 7;
	}
	.check {
		fill: none;
		stroke: #ffffff;
		stroke-width: 4;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.mark {
		font: 700 20px system-ui, sans-serif;
		text-anchor: middle;
	}
	.count {
		font: 700 13px system-ui, sans-serif;
		text-anchor: middle;
	}
	.label {
		font: 600 15px system-ui, sans-serif;
		text-anchor: middle;
		fill: #1d2b30;
		stroke: #ffffff;
		stroke-width: 4px;
		paint-order: stroke;
	}
	.piece path {
		fill: #f9a825;
		stroke: #5d4037;
		stroke-width: 2.5;
	}
</style>
