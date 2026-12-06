<script lang="ts">
	// Ett utskick som det ser ut hos mottagaren. HTML:en visas i en sandlåda utan skript.
	import { fmtDateTime } from '#lib/api/client.ts';
	import { attachmentUrl, categoryLabels, type MessageDetail } from './api.ts';

	let { detail, onclose }: { detail: MessageDetail; onclose?: () => void } = $props();
	const kb = (n: number) => `${Math.max(1, Math.round(n / 1024))} kB`;
	const statusLabel: Record<string, string> = { sent: 'Skickat', failed: 'Misslyckades', pending: 'Skickas' };
	const statusTone: Record<string, string> = { sent: 'green', failed: 'red', pending: 'accent' };
</script>

<article class="message">
	<header>
		<div>
			<h3>{detail.summary.subject}</h3>
			<p class="muted small">
				{detail.from} · {fmtDateTime(detail.summary.created_at)} · {categoryLabels[detail.summary.category] ?? detail.summary.category}
			</p>
		</div>
		{#if onclose}<button class="btn ghost small" onclick={onclose} aria-label="Stäng">✕</button>{/if}
	</header>
	<iframe title="Utskicket {detail.summary.subject}" sandbox="" srcdoc={detail.html}></iframe>
	{#if detail.attachments.length > 0}
		<p class="attachments">
			{#each detail.attachments as a (a.id)}
				<a class="btn small" href={attachmentUrl(detail.summary.id, a.id)}>📎 {a.filename} <span class="muted">({kb(a.size)})</span></a>
			{/each}
		</p>
	{/if}
	{#if detail.recipients}
		<details>
			<summary>{detail.summary.sent} av {detail.summary.recipient_count} skickade{detail.summary.failed ? `, ${detail.summary.failed} misslyckades` : ''}</summary>
			<ul class="recipients">
				{#each detail.recipients as r (r.email)}
					<li>
						<span>{r.name} <span class="muted small">{r.reasons.join(' · ')}</span></span>
						<span class="badge {statusTone[r.status]}" title={r.last_error ?? ''}>{statusLabel[r.status] ?? r.status}</span>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
</article>

<style>
	header {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
	}
	h3 {
		margin: 0;
	}
	iframe {
		width: 100%;
		height: 420px;
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		background: #f4f1ea;
		margin-top: var(--space-2);
	}
	.attachments {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.recipients {
		list-style: none;
		padding: 0;
		margin: var(--space-2) 0 0;
		max-height: 260px;
		overflow-y: auto;
	}
	.recipients li {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 4px 0;
		border-bottom: 1px solid var(--border);
	}
	summary {
		cursor: pointer;
		color: var(--primary);
		margin-top: var(--space-2);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
