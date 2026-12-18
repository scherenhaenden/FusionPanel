<script lang="ts">
  import { locale, setLocale, t, type Locale } from './index';

  function handleChange(event: Event) {
    const target = event.currentTarget as HTMLSelectElement;
    setLocale(target.value as Locale);
  }
</script>

<select
  aria-label={t('Language', $locale)}
  value={$locale}
  onchange={handleChange}
  class="rounded border border-gray-300 bg-white p-1 text-sm text-gray-800 dark:border-gray-600 dark:bg-gray-800 dark:text-white"
>
  <option value="en">English</option>
  <option value="es">Español</option>
  <option value="de">Deutsch</option>
</select>
