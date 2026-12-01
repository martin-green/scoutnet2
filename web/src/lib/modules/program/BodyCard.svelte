<script lang="ts">
	// Märkens kort på avdelningens översikt: steg som väntar på att en ledare godkänner dem.
	import type { Body } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';
	import { troopProgram, type TroopProgram } from './api.ts';

	let { body }: { body: Body } = $props();

	let prog = $state<TroopProgram | null>(null);
	$effect(() => {
		const key = `${body.kind}-${body.number}`;
		prog = null;
		if (body.kind !== 'troop' || !body.permissions.includes('program_write')) return;
		let current = true;
		troopProgram(key)
			.then((p) => current && (prog = p))
			.catch(() => {});
		return () => (current = false);
	});
	const earned = $derived(prog?.scouts.reduce((n, s) => n + s.badges.length, 0) ?? 0);
</script>

{#if prog?.map && prog.pending.length > 0}
	<section class="card program">
		<div>
			<h2>Märken</h2>
			<p>
				<span class="badge accent">{prog.pending.length} {prog.pending.length === 1 ? 'steg väntar' : 'steg väntar'} på godkännande</span>
				<span class="muted">· {earned} märken tagna i avdelningen</span>
			</p>
		</div>
		<a class="btn" href={bodyHref(body, 'marken')}>🧭 Godkänn</a>
	</section>
{/if}

<style>
	.program {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-3);
		flex-wrap: wrap;
		margin-bottom: var(--space-5);
	}
	.program h2,
	.program p {
		margin: 0 0 4px;
	}
</style>
