<script>
  import { double } from "./lib.js";

  export let name;

  const bad = double(name.missing) + double("x");
</script>

<div>{bad}</div>
