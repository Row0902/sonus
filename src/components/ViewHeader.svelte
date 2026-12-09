<script lang="ts">
  interface Props {
    title: string;
    breadcrumb: string;
    status?: string;
  }

  let { title, breadcrumb, status }: Props = $props();
</script>

<header class="view-header">
  <div>
    <h1 class="view-title" id="view-title" tabindex="-1">{title}</h1>
    <p class="breadcrumb">{breadcrumb}</p>
  </div>
  {#if status}
    <p class="engine-pill">
      <span class="status-dot" aria-hidden="true"></span>
      <span>{status}</span>
    </p>
  {/if}
</header>
