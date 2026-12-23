<script lang="ts">
  import { describeChange } from "svelte-shared-fixture";
  import Badge from "../../shared/Badge.svelte";
  import Counter from "./components/Counter.svelte";
  import Header from "./components/Header.svelte";

  let total = $state(0);
</script>

<Header title="Hello from Svelte" />
<Counter start={2} onchange={(value: number) => (total = value)} />
<p class="total">Last change: {total}</p>
<Badge label={describeChange(total)} />
