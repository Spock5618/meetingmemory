type Refresh = () => Promise<void>;

let refresh: Refresh | null = null;

/**
 * Registers the people directory refresh callback without making the meetings
 * feature import the people store (which already imports meetings).
 */
export function registerPeopleRefresh(callback: Refresh): void {
  refresh = callback;
}

export async function refreshPeopleIfLoaded(): Promise<void> {
  if (refresh) {
    await refresh();
  }
}
