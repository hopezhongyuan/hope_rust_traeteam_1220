import { reactive } from 'vue';
import { fetchShopBrand, SHOP_BRAND_ENDPOINT } from '../api/brand';
import { session } from './session';

export const brandState = reactive({
  name: '',
  logoUrl: '',
  loaded: false,
  loading: false,
  loadedToken: '',
});

let inflight: Promise<void> | null = null;

export function applySavedShopBrand(name: string, logoUrl: string | null | undefined): void {
  brandState.name = name.trim();
  brandState.logoUrl = (logoUrl || '').trim();
  brandState.loaded = true;
}

export function resetBrandState(): void {
  brandState.name = '';
  brandState.logoUrl = '';
  brandState.loaded = false;
  brandState.loadedToken = '';
}

export function loadShopBrand(force = false): Promise<void> {
  const token = session.token || '';
  if (brandState.loaded && brandState.loadedToken === token && !force) return Promise.resolve();
  if (inflight) return inflight;
  brandState.loading = true;
  inflight = (async () => {
    const profile = await fetchShopBrand(SHOP_BRAND_ENDPOINT);
    if (profile) {
      applySavedShopBrand(profile.name, profile.logoUrl);
    } else {
      brandState.name = '';
      brandState.logoUrl = '';
      brandState.loaded = true;
    }
    brandState.loadedToken = token;
  })().finally(() => {
    brandState.loading = false;
    inflight = null;
  });
  return inflight;
}
