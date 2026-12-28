<script lang="ts">
	import Card from "./Card.svelte";
	import type { PageProps } from "./$types";

	let { data }: PageProps = $props();
</script>

<Card title={data.title} />
