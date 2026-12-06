<script lang="ts">
  import { enabled } from "virtual:sosie/demo";
  import { privacyPage } from "#lib/pages.ts";
  import ProsePage from "#lib/prose-page.svelte";
</script>

<ProsePage page={privacyPage(enabled)} />
