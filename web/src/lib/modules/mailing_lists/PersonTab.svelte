<script lang="ts">
	// Fliken Utskick i personkortet och på Min profil: arkivet med utskick till personen, till
	// personens vårdnadshavare eller till personen som vårdnadshavare.
	import { ApiError, fmtDateTime } from '#lib/api/client.ts';
	import MessageView from './MessageView.svelte';
	import { archive, message, type ArchiveItem, type MessageDetail } from './api.ts';

	let { personId }: { personId: string; tab: string } = $props();

	let items = $state<ArchiveItem[] | null>(null);
	let error = $state<string | null>(null);
	let open = $state<MessageDetail | null>(null);

	$effect(() => {
		const id = personId;
		let current = true;
		archive(id)
			.then((a) => current && (items = a))
			.catch((e) => current && (error = e instanceof ApiError && e.status === 403 ? 'Du får inte se utskicken.' : String(e)));
		return () => (current = false);
	});

	async function show(id: string) {
		try {
			open = await message(id);
		} catch (e) {
			error = String(e);
		}
	}
</script>

<section>
	<h3>Utskick</h3>
	{#if error}
		<p class="muted">{error}</p>
	{:else if !items}
		<p class="muted">Laddar…</p>
	{:else if open}
		<MessageView detail={open} onclose={() => (open = null)} />
	{:else if items.length === 0}
		<p class="muted">Inga utskick ännu.</p>
	{:else}
		<ul class="archive">
			{#each items as m (m.id)}
				<li>
					<button class="link" onclick={() => show(m.id)}>
						<strong>{m.subject}</strong>
						<span class="muted small">{fmtDateTime(m.created_at)} · {m.sender_name} via {m.list_names.join(', ')}{m.attachments ? ` · 📎 ${m.attachments}` : ''}</span>
						<span class="muted small">{m.reasons.join(' · ')}</span>
					</button>
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	h3 {
		margin-top: 0;
	}
	.archive {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.archive li {
		border-bottom: 1px solid var(--border);
	}
	.link {
		all: unset;
		box-sizing: border-box;
		cursor: pointer;
		display: flex;
		flex-direction: column;
		gap: 2px;
		width: 100%;
		padding: 8px 0;
	}
	.link:hover strong,
	.link:focus-visible strong {
		color: var(--primary);
		text-decoration: underline;
	}
	.small {
		font-size: 0.82rem;
	}
</style>
