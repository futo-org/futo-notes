<script lang="ts">
  import {
    deleteImage,
    getImageWebPath,
    listImageFiles,
    type ImageFileEntry,
  } from '$features/images/imageFiles';
  import { vaultAvailability } from '$features/storage/vaultAvailability.svelte';
  import { puppetRefusal, puppetVerb, registerPuppetVerbs } from '$app/puppet/puppetRegistry';
  import { localizedFileSize, localizedRelativeTime, localizedText } from '$shared/localization';

  let images: ImageFileEntry[] = $state([]);
  let selectedImage: string | null = $state(null);
  let menuOpen = $state(false);
  let loading = $state(true);

  async function loadImages(): Promise<void> {
    loading = true;
    try {
      images = await listImageFiles();
    } catch (e) {
      console.warn('Failed to load images:', e);
      images = [];
    } finally {
      loading = false;
    }
  }

  async function handleDelete(): Promise<void> {
    if (!selectedImage) return;
    const filename = selectedImage;
    try {
      await deleteImage(filename);
      images = images.filter((img) => img.filename !== filename);
      selectedImage = null;
      menuOpen = false;
    } catch (e) {
      console.warn('Failed to delete image:', e);
    }
  }

  // Each verb exists while the markup below draws its control: the list's rows, or the
  // selected image's Back and ⋯, and Delete only in the open menu.
  $effect(() =>
    registerPuppetVerbs(() => {
      if (loading || images.length === 0) return [];
      if (!selectedImage) {
        return [
          puppetVerb('SelectImage', { filename: 'string' }, (args) => {
            const filename = args.filename as string;
            if (!images.some((image) => image.filename === filename)) {
              return puppetRefusal(400, `no such image: ${filename}`);
            }
            selectedImage = filename;
            return undefined;
          }),
        ];
      }
      return [
        puppetVerb(
          'DeselectImage',
          {},
          () => {
            selectedImage = null;
            menuOpen = false;
          },
          { controls: ['sidebar.images.backAccessibilityLabel'] },
        ),
        puppetVerb(
          'ToggleImageMenu',
          {},
          () => {
            menuOpen = !menuOpen;
          },
          {
            controls: [
              'sidebar.images.optionsAccessibilityLabel',
              'sidebar.images.closeMenuAccessibilityLabel',
            ],
          },
        ),
        ...(menuOpen
          ? [
              puppetVerb(
                'DeleteSelectedImage',
                {},
                () => {
                  if (vaultAvailability.unavailable) {
                    return puppetRefusal(409, 'the vault is unavailable, so Delete is disabled');
                  }
                  return handleDelete();
                },
                { controls: ['sidebar.images.delete'] },
              ),
            ]
          : []),
      ];
    }),
  );

  function getSelectedEntry(): ImageFileEntry | undefined {
    return images.find((img) => img.filename === selectedImage);
  }

  $effect(() => {
    loadImages();
  });
</script>

<div class="sidebar-image-view">
  {#if loading}
    <div class="sidebar-image-empty">{localizedText('sidebar.images.loading')}</div>
  {:else if images.length === 0}
    <div class="sidebar-image-empty">{localizedText('sidebar.images.empty')}</div>
  {:else if selectedImage}
    {@const entry = getSelectedEntry()}
    <div class="sidebar-image-detail">
      <div class="sidebar-image-detail-header">
        <button
          class="sidebar-image-back"
          aria-label={localizedText('sidebar.images.backAccessibilityLabel')}
          onclick={() => {
            selectedImage = null;
            menuOpen = false;
          }}
        >
          <svg
            width="18"
            height="18"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <polyline points="15 18 9 12 15 6" />
          </svg>
        </button>
        <div class="sidebar-image-detail-menu-anchor">
          <button
            class="sidebar-image-menu-btn"
            aria-label={localizedText('sidebar.images.optionsAccessibilityLabel')}
            onclick={() => {
              menuOpen = !menuOpen;
            }}
          >
            <svg
              width="18"
              height="18"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <circle cx="12" cy="5" r="1" /><circle cx="12" cy="12" r="1" /><circle
                cx="12"
                cy="19"
                r="1"
              />
            </svg>
          </button>
          {#if menuOpen}
            <button
              type="button"
              class="sidebar-image-menu-backdrop"
              aria-label={localizedText('sidebar.images.closeMenuAccessibilityLabel')}
              onclick={() => {
                menuOpen = false;
              }}
            ></button>
            <div class="sidebar-image-menu">
              <button
                class="danger"
                disabled={vaultAvailability.unavailable}
                onclick={handleDelete}
              >
                {localizedText('sidebar.images.delete')}
              </button>
            </div>
          {/if}
        </div>
      </div>
      <div class="sidebar-image-preview">
        {#await getImageWebPath(selectedImage)}
          <div class="sidebar-image-empty">{localizedText('sidebar.images.loading')}</div>
        {:then url}
          <img src={url} alt={selectedImage} />
        {:catch}
          <div class="sidebar-image-empty">{localizedText('sidebar.images.failed')}</div>
        {/await}
      </div>
      <div class="sidebar-image-info">
        <div class="sidebar-image-info-name">{selectedImage}</div>
        {#if entry}
          <div class="sidebar-image-info-size">
            {localizedFileSize(entry.size)} · {localizedRelativeTime(entry.mtime)}
          </div>
        {/if}
      </div>
    </div>
  {:else}
    <div class="sidebar-image-grid">
      {#each images as image (image.filename)}
        <button
          class="sidebar-image-thumb-btn"
          onclick={() => {
            selectedImage = image.filename;
          }}
        >
          {#await getImageWebPath(image.filename)}
            <div class="sidebar-image-thumb-placeholder"></div>
          {:then url}
            <img class="sidebar-image-thumb" src={url} alt={image.filename} loading="lazy" />
          {:catch}
            <div class="sidebar-image-thumb-placeholder"></div>
          {/await}
          <span class="sidebar-image-thumb-label">{image.filename}</span>
          <span class="sidebar-image-thumb-meta">
            {localizedFileSize(image.size)} · {localizedRelativeTime(image.mtime)}
          </span>
        </button>
      {/each}
    </div>
  {/if}
</div>
