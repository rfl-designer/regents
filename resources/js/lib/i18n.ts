import { usePage } from '@inertiajs/react';

import { dictionaries, type Key, type Locale, LOCALES } from '@/lib/dictionary';

export type { Key, Locale };
export type Params = Record<string, string | number>;
export type Translate = (key: Key, params?: Params) => string;

/** A language the server sent that the interface does not speak reads as Portuguese. */
export function localeOf(value: unknown): Locale {
    return LOCALES.find((locale) => locale === value) ?? 'pt-BR';
}

/**
 * The text of `key` in `locale`, with each `{name}` replaced by `params.name`. A text of two forms, `one|other`, takes
 * the form that `params.count` asks for in that language: "{count} arquivo|{count} arquivos".
 */
export function translate(locale: Locale, key: Key, params: Params = {}): string {
    const text = dictionaries[locale][key];
    const forms = text.split('|');
    const form =
        forms.length > 1 && typeof params.count === 'number'
            ? forms[new Intl.PluralRules(locale).select(params.count) === 'one' ? 0 : 1]
            : forms[0];

    return form.replace(/\{(\w+)\}/g, (placeholder, name: string) =>
        name in params ? formatParam(locale, params[name]) : placeholder,
    );
}

function formatParam(locale: Locale, value: string | number): string {
    return typeof value === 'number' ? formatNumber(locale, value) : value;
}

const formatters = new Map<string, Intl.DateTimeFormat | Intl.NumberFormat>();

function cached<T extends Intl.DateTimeFormat | Intl.NumberFormat>(
    kind: 'date' | 'number',
    locale: Locale,
    options: object | undefined,
    make: () => T,
): T {
    const id = `${kind}:${locale}:${JSON.stringify(options ?? {})}`;
    let formatter = formatters.get(id);
    if (!formatter) {
        formatter = make();
        formatters.set(id, formatter);
    }

    return formatter as T;
}

/** `value` in the groups and decimals of the language: 12.400 in Portuguese, 12,400 in English. */
export function formatNumber(locale: Locale, value: number, options?: Intl.NumberFormatOptions): string {
    return cached('number', locale, options, () => new Intl.NumberFormat(locale, options)).format(value);
}

const SHORT: Intl.DateTimeFormatOptions = { dateStyle: 'short', timeStyle: 'short' };

/** A moment, in the order and the clock of the language. The default is the short date with the short time. */
export function formatDate(
    locale: Locale,
    value: string | number | Date,
    options: Intl.DateTimeFormatOptions = SHORT,
): string {
    return cached('date', locale, options, () => new Intl.DateTimeFormat(locale, options)).format(new Date(value));
}

/** The language of the page, which the server shares as `locale`, and what speaks it. */
export function useI18n() {
    const locale = localeOf(usePage<{ locale?: string }>().props.locale);

    return {
        locale,
        t: (key: Key, params?: Params) => translate(locale, key, params),
        number: (value: number, options?: Intl.NumberFormatOptions) => formatNumber(locale, value, options),
        date: (value: string | number | Date, options?: Intl.DateTimeFormatOptions) =>
            formatDate(locale, value, options),
    };
}
