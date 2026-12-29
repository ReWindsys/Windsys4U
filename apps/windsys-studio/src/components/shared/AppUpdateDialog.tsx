import * as React from 'react';
import { ArrowRight, ArrowUpCircle, ExternalLink } from 'lucide-react';
import { studioApi } from '../../api/bridge';
import { useStudio } from '../../store/studioStore';
import {
  Badge,
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../ui';

function formatPublishedDate(raw: string): string {
  if (!raw) return '';
  const dt = new Date(raw);
  if (Number.isNaN(dt.getTime())) return '';
  return new Intl.DateTimeFormat('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).format(dt);
}

function renderInlineMarkdown(text: string, onOpenUrl: (url: string) => void): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  const tokenRe = /(`[^`]+`|\*\*[^*]+\*\*|\[[^\]]+\]\(https:\/\/[^)\s]+\))/g;
  let lastIndex = 0;
  let keyIdx = 0;
  let match: RegExpExecArray | null;

  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code
          key={`c-${keyIdx++}`}
          className="rounded-[4px] border border-border bg-subtle px-1 py-0.5 font-mono text-[11.5px] text-fg [overflow-wrap:anywhere]"
        >
          {token.slice(1, -1)}
        </code>
      );
    } else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(
        <strong key={`b-${keyIdx++}`} className="font-semibold text-fg">
          {token.slice(2, -2)}
        </strong>
      );
    } else {
      const linkMatch = token.match(/^\[([^\]]+)\]\((https:\/\/[^)\s]+)\)$/);
      if (linkMatch) {
        const [, label, href] = linkMatch;
        nodes.push(
          <button
            key={`l-${keyIdx++}`}
            type="button"
            onClick={() => onOpenUrl(href)}
            className="inline font-medium text-primary underline underline-offset-2 hover:text-primary-hover cursor-pointer"
          >
            {label}
          </button>
        );
      } else {
        nodes.push(token);
      }
    }
    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }
  return nodes;
}

function splitTableCells(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((cell) => cell.trim());
}

function isTableSeparatorLine(line: string): boolean {
  const cells = splitTableCells(line);
  return cells.length > 0 && cells.every((c) => /^:?-{2,}:?$/.test(c));
}

function ReleaseNotesView({
  body,
  onOpenUrl,
}: {
  body: string;
  onOpenUrl: (url: string) => void;
}) {
  const blocks = React.useMemo(() => {
    const cleaned = body.replace(/<!--[\s\S]*?-->/g, '').replace(/\r\n/g, '\n');
    const lines = cleaned.split('\n');
    const parsed: Array<
      | { kind: 'heading'; level: number; text: string }
      | { kind: 'list'; ordered: boolean; items: string[] }
      | { kind: 'table'; headers: string[]; rows: string[][] }
      | { kind: 'paragraph'; text: string }
    > = [];

    let i = 0;
    while (i < lines.length) {
      const trimmed = lines[i].trim();
      if (!trimmed) {
        i++;
        continue;
      }

      const headingMatch = trimmed.match(/^(#{1,4})\s+(.*)$/);
      if (headingMatch) {
        parsed.push({
          kind: 'heading',
          level: headingMatch[1].length,
          text: headingMatch[2].trim(),
        });
        i++;
        continue;
      }

      if (trimmed.includes('|') && i + 1 < lines.length && isTableSeparatorLine(lines[i + 1])) {
        const headers = splitTableCells(trimmed);
        i += 2;
        const rows: string[][] = [];
        while (i < lines.length && lines[i].trim().includes('|') && lines[i].trim() !== '') {
          rows.push(splitTableCells(lines[i]));
          i++;
        }
        parsed.push({ kind: 'table', headers, rows });
        continue;
      }

      if (/^[-*•]\s+/.test(trimmed)) {
        const items: string[] = [];
        while (i < lines.length && /^[-*•]\s+/.test(lines[i].trim())) {
          items.push(lines[i].trim().replace(/^[-*•]\s+/, ''));
          i++;
        }
        parsed.push({ kind: 'list', ordered: false, items });
        continue;
      }

      if (/^\d+\.\s+/.test(trimmed)) {
        const items: string[] = [];
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          items.push(lines[i].trim().replace(/^\d+\.\s+/, ''));
          i++;
        }
        parsed.push({ kind: 'list', ordered: true, items });
        continue;
      }

      const paraLines: string[] = [];
      while (i < lines.length) {
        const cur = lines[i].trim();
        if (
          !cur ||
          /^#{1,4}\s+/.test(cur) ||
          /^[-*•]\s+/.test(cur) ||
          /^\d+\.\s+/.test(cur) ||
          (cur.includes('|') && i + 1 < lines.length && isTableSeparatorLine(lines[i + 1]))
        ) {
          break;
        }
        paraLines.push(cur);
        i++;
      }
      parsed.push({ kind: 'paragraph', text: paraLines.join(' ') });
    }
    return parsed;
  }, [body]);

  if (blocks.length === 0) {
    return (
      <div className="rounded-[8px] border border-border bg-surface p-3.5 text-[12.5px] text-fg-muted">
        暂无更新日志说明，请前往 Release 页面查看详情。
      </div>
    );
  }

  return (
    <div className="selectable flex flex-col gap-2.5 rounded-[8px] border border-border bg-surface p-3.5 text-[12.5px] leading-relaxed text-fg-secondary [overflow-wrap:anywhere]">
      {blocks.map((block, idx) => {
        if (block.kind === 'heading') {
          const cls =
            block.level <= 2
              ? 'mt-1 text-[13.5px] font-semibold text-fg'
              : 'mt-1 text-[12.5px] font-semibold text-fg';
          return (
            <div key={idx} className={cls}>
              {renderInlineMarkdown(block.text, onOpenUrl)}
            </div>
          );
        }
        if (block.kind === 'list') {
          const ListTag = block.ordered ? 'ol' : 'ul';
          return (
            <ListTag
              key={idx}
              className={
                block.ordered
                  ? 'ml-5 flex list-decimal flex-col gap-1'
                  : 'ml-5 flex list-disc flex-col gap-1'
              }
            >
              {block.items.map((item, itemIdx) => (
                <li key={itemIdx}>{renderInlineMarkdown(item, onOpenUrl)}</li>
              ))}
            </ListTag>
          );
        }
        if (block.kind === 'table') {
          return (
            <div key={idx} className="overflow-x-auto rounded-[6px] border border-border">
              <table className="w-full border-collapse text-left text-[11.5px]">
                <thead className="bg-subtle text-fg">
                  <tr>
                    {block.headers.map((h, hIdx) => (
                      <th
                        key={hIdx}
                        className="border-b border-border px-2.5 py-1.5 font-semibold whitespace-nowrap"
                      >
                        {h}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {block.rows.map((row, rIdx) => (
                    <tr key={rIdx}>
                      {row.map((cell, cIdx) => (
                        <td
                          key={cIdx}
                          className={
                            cIdx === row.length - 1
                              ? 'px-2.5 py-1.5 font-mono text-[11px] text-fg [overflow-wrap:anywhere]'
                              : 'px-2.5 py-1.5 tabular-nums whitespace-nowrap'
                          }
                        >
                          {renderInlineMarkdown(cell, onOpenUrl)}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        }
        return <p key={idx}>{renderInlineMarkdown(block.text, onOpenUrl)}</p>;
      })}
    </div>
  );
}

export function AppUpdateDialog() {
  const s = useStudio();
  const info = s.appUpdate;
  const open = s.appUpdateDialogOpen && Boolean(info);

  const openUrl = React.useCallback(
    async (url: string) => {
      try {
        await studioApi.openExternalUrl(url);
      } catch (err) {
        s.notify(`打开链接失败：${String(err)}`, 'danger');
      }
    },
    [s]
  );

  if (!info) return null;

  const isIgnored = s.prefs.ignoredAppUpdateVersion === info.latestAppVersion;
  const publishedDate = formatPublishedDate(info.publishedAt);
  const subtitle = [info.releaseName || info.releaseTag, publishedDate ? `发布于 ${publishedDate}` : '']
    .filter(Boolean)
    .join(' · ');

  return (
    <Dialog open={open} onOpenChange={s.setAppUpdateDialogOpen}>
      <DialogContent className="w-[min(640px,92vw)] max-h-[86vh]">
        <DialogHeader>
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-primary-soft text-primary">
              <ArrowUpCircle className="h-4.5 w-4.5" strokeWidth={1.9} aria-hidden="true" />
            </div>
            <div className="min-w-0">
              <DialogTitle>发现 Windsys Studio 新版本</DialogTitle>
              <DialogDescription className="truncate">{subtitle}</DialogDescription>
            </div>
          </div>
        </DialogHeader>

        <DialogBody>
          <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 rounded-[8px] border border-border bg-subtle/70 px-3.5 py-2.5">
            <div className="min-w-0">
              <div className="text-[11px] font-medium text-fg-muted">当前本地版本</div>
              <div className="mt-0.5 font-mono text-[14px] font-semibold text-fg-secondary tabular-nums">
                v{info.currentVersion}
              </div>
            </div>
            <ArrowRight className="h-4 w-4 shrink-0 text-fg-muted" aria-hidden="true" />
            <div className="min-w-0">
              <div className="text-[11px] font-medium text-fg-muted">最新在线版本</div>
              <div className="mt-0.5 flex flex-wrap items-center gap-1.5">
                <span className="font-mono text-[14px] font-semibold text-primary tabular-nums">
                  v{info.latestAppVersion}
                </span>
                {info.releaseTag && <Badge variant="info">{info.releaseTag}</Badge>}
                {isIgnored && <Badge variant="neutral">已忽略弹窗</Badge>}
              </div>
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <div className="text-[12px] font-semibold text-fg">完整更新日志</div>
            <ReleaseNotesView body={info.body} onOpenUrl={openUrl} />
          </div>
        </DialogBody>

        <DialogFooter className="flex-wrap justify-between gap-2">
          <div>
            {isIgnored ? (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void s.ignoreAppUpdate(null)}
              >
                取消忽略
              </Button>
            ) : (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void s.ignoreAppUpdate(info.latestAppVersion)}
              >
                忽略此版本
              </Button>
            )}
          </div>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="secondary"
              onClick={() => s.setAppUpdateDialogOpen(false)}
            >
              稍后提醒
            </Button>
            <Button
              size="sm"
              variant="primary"
              onClick={() => void openUrl(info.releaseUrl)}
            >
              <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              前往 Release 下载
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
