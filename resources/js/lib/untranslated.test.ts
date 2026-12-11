import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';

import ts from 'typescript';
import { expect, test } from 'vite-plus/test';

import { dictionaries } from '@/lib/dictionary';

const ROOT = join(process.cwd(), 'resources/js');

/** Words that read the same in both languages: the domain terms, brand names, keys and units. */
const SAME_IN_BOTH = new Set([
    'Agent',
    'Agents',
    'Run',
    'Runs',
    'Routine',
    'Routines',
    'Channel',
    'Channels',
    'Thread',
    'Threads',
    'Task',
    'Tasks',
    'Board',
    'Budget',
    'Budgets',
    'Wiki',
    'Device',
    'Devices',
    'Member',
    'Members',
    'Owner',
    'Admin',
    'Workspace',
    'Workspaces',
    'Message',
    'Messages',
    'DirectMessage',
    'DirectMessages',
    'Regents',
    'MCP',
    'CLI',
    'URL',
    'ID',
    'DeviceGrant',
    'DeviceGrants',
    'DeviceRoot',
    'DeviceRoots',
    'Laravel',
    'Enter',
    'Esc',
    'Markdown',
    'OK',
    'KB',
    'MB',
    'GB',
    'ms',
    'min',
    'tokens',
    'token',
    'bytes',
    'Web',
    'Push',
]);

/** Commands and addresses that people copy, as the samples in a field: they read the same in both languages. */
const CODE_SAMPLES = new Set(['regents-device service', 'github', 'https://api.githubcopilot.com/mcp/']);

const ATTRIBUTES = new Set(['placeholder', 'aria-label', 'title', 'alt', 'label', 'aria-description']);

/** A word that only Portuguese uses, or a letter that only Portuguese writes with: a literal with one reads as Portuguese. */
const ACCENT = /[áàâãéêíóôõúçÁÀÂÃÉÊÍÓÔÕÚÇ]/;
const STOPWORD =
    /\b(?:de|do|da|dos|das|para|com|não|uma|que|os|as|por|sem|ou|ainda|nenhum|nenhuma|seu|sua|nova|novo|todos|todas)\b/;

/** An accent, or a stopword in a phrase: a path like `/do-not-disturb` has no space and reads as code. */
function hintsPortuguese(text: string): boolean {
    return ACCENT.test(text) || (/\s/.test(text.trim()) && STOPWORD.test(text));
}

/** A formatter that fixes the language of the date or the number, instead of asking the page. */
const FIXED_FORMATTER = /(?:Intl\.\w+|toLocale\w*)\(\s*['"]pt-BR['"]/;

/** The sources with text for people: the screens, and the modules of labels. The dictionary and the tests hold text by design. */
const SOURCE = /^(?!dictionary\.ts$)(?!.*\.test\.).+\.tsx?$/;

/** A property of an object that names text for people: `{ label: 'Dias úteis' }`. */
const TEXT_PROPERTIES = new Set(['label', 'title', 'hint', 'text', 'description', 'placeholder', 'message']);

function files(dir: string): string[] {
    return readdirSync(dir).flatMap((name) => {
        const path = join(dir, name);

        return statSync(path).isDirectory() ? files(path) : SOURCE.test(name) ? [path] : [];
    });
}

function hasWords(text: string): boolean {
    if (text in dictionaries['pt-BR'] || CODE_SAMPLES.has(text.trim())) {
        return false;
    }

    return text
        .split(/[^\p{L}]+/u)
        .some((word) => word.length > 1 && !SAME_IN_BOTH.has(word) && !/^[A-Z]+$/.test(word));
}

/** A sample of what to type, like `from:me`, is code and reads the same in both languages. */
function inCode(node: ts.Node): boolean {
    return ts.isJsxElement(node.parent) && node.parent.openingElement.tagName.getText() === 'code';
}

function insideTranslation(node: ts.Node): boolean {
    for (let parent = node.parent; parent; parent = parent.parent) {
        if (
            ts.isCallExpression(parent) &&
            ts.isIdentifier(parent.expression) &&
            ['t', 'translate'].includes(parent.expression.text)
        ) {
            return true;
        }
    }

    return false;
}

/** A literal shown as a child of an element: `{ok ? 'Salvo' : 'Salvar'}`, `{open && 'Aberto'}` or a template of them. */
function shownInJsx(node: ts.Node): boolean {
    let current = node.parent;
    while (
        ts.isConditionalExpression(current) ||
        ts.isParenthesizedExpression(current) ||
        ts.isTemplateExpression(current) ||
        ts.isTemplateSpan(current) ||
        (ts.isBinaryExpression(current) &&
            [
                ts.SyntaxKind.AmpersandAmpersandToken,
                ts.SyntaxKind.BarBarToken,
                ts.SyntaxKind.QuestionQuestionToken,
            ].includes(current.operatorToken.kind))
    ) {
        current = current.parent;
    }

    return ts.isJsxExpression(current) && !ts.isJsxAttribute(current.parent);
}

/** Every text of the interface in `source` that does not go through `t()`, as `line: text`. */
export function untranslated(source: string, name = 'file.tsx'): string[] {
    const file = ts.createSourceFile(name, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    const found: string[] = [];
    const add = (node: ts.Node, text: string) =>
        found.push(
            `${file.getLineAndCharacterOfPosition(node.getStart()).line + 1}: ${text.trim().replace(/\s+/g, ' ')}`,
        );

    const visit = (node: ts.Node) => {
        if (ts.isJsxText(node) && hasWords(node.text) && !inCode(node)) {
            add(node, node.text);
        } else if (ts.isJsxAttribute(node) && ATTRIBUTES.has(node.name.getText())) {
            const value = node.initializer;
            const literals: ts.Node[] = [];
            const collect = (child: ts.Node) => {
                if (ts.isStringLiteralLike(child) || ts.isTemplateHead(child)) literals.push(child);
                if (
                    !ts.isObjectLiteralExpression(child) &&
                    !(ts.isCallExpression(child) && ts.isIdentifier(child.expression) && child.expression.text === 't')
                ) {
                    ts.forEachChild(child, collect);
                }
            };
            if (value) collect(value);
            literals
                .filter((literal) => hasWords((literal as ts.StringLiteral).text))
                .forEach((l) => add(l, (l as ts.StringLiteral).text));
        } else if (
            ts.isPropertyAssignment(node) &&
            TEXT_PROPERTIES.has(node.name.getText()) &&
            ts.isStringLiteralLike(node.initializer) &&
            hasWords(node.initializer.text)
        ) {
            add(node, node.initializer.text);
        } else if (
            (ts.isStringLiteralLike(node) ||
                ts.isTemplateHead(node) ||
                ts.isTemplateMiddle(node) ||
                ts.isTemplateTail(node)) &&
            !insideTranslation(node) &&
            shownInJsx(node) &&
            hasWords(node.text)
        ) {
            add(node, node.text);
        } else if (
            (ts.isStringLiteralLike(node) ||
                ts.isTemplateHead(node) ||
                ts.isTemplateMiddle(node) ||
                ts.isTemplateTail(node)) &&
            !ts.isImportDeclaration(node.parent) &&
            !ts.isJsxAttribute(node.parent) &&
            !insideTranslation(node) &&
            hintsPortuguese(node.text)
        ) {
            add(node, node.text);
        }
        ts.forEachChild(node, visit);
    };
    visit(file);
    source.split('\n').forEach((line, index) => FIXED_FORMATTER.test(line) && found.push(`${index + 1}: pt-BR`));

    return [...new Set(found)];
}

test('the scan finds a fixed text that a person would read', () => {
    const planted = `export const A = () => <button title="Fechar a janela" aria-label={\`Abrir \${x}\`}>Salvar tudo</button>;
const label = cond ? 'Não foi possível' : t('common.save');
const shown = <i>{busy ? 'Carregando' : t('common.save')}</i>;
const fmt = new Intl.NumberFormat('pt-BR');
const ok = <p title={t('common.close')}>Agent <b>Run</b></p>;`;

    expect(untranslated(planted)).toEqual([
        '1: Fechar a janela',
        '1: Abrir',
        '1: Salvar tudo',
        '2: Não foi possível',
        '3: Carregando',
        '4: pt-BR',
    ]);
});

test('no screen has a text of the interface outside the dictionary', () => {
    const offenders = files(ROOT).flatMap((path) =>
        untranslated(readFileSync(path, 'utf8'), path).map((hit) => `${relative(ROOT, path)}:${hit}`),
    );

    expect(offenders).toEqual([]);
});
