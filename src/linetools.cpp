#include "linetools.h"

#include <QCollator>
#include <QSet>
#include <QStringList>

#include <algorithm>

namespace LineTools {

int visibleLength(const QString &line)
{
    int count = 0;
    for (int i = 0; i < line.size(); ++i) {
        if (line.at(i).isLowSurrogate())
            continue;
        ++count;
    }
    return count;
}

QString transform(const QString &text, int operation)
{
    if (text.isEmpty())
        return text;

    QString body = text;
    const bool trailingNewline = body.endsWith(QLatin1Char('\n'));
    if (trailingNewline)
        body.chop(1);

    QStringList lines = body.split(QLatin1Char('\n'));

    switch (operation) {
    case SortAscending:
    case SortDescending: {
        QCollator collator;
        collator.setNumericMode(true);
        collator.setCaseSensitivity(Qt::CaseInsensitive);
        const bool descending = operation == SortDescending;
        std::stable_sort(lines.begin(), lines.end(), [&](const QString &a, const QString &b) {
            int order = collator.compare(a, b);
            if (order == 0)
                order = a.compare(b); // "apple" and "Apple" still land in a fixed order
            return descending ? order > 0 : order < 0;
        });
        break;
    }
    case ShortestFirst:
    case LongestFirst: {
        const bool longest = operation == LongestFirst;
        QVector<QPair<int, QString>> keyed;
        keyed.reserve(lines.size());
        for (const QString &line : std::as_const(lines))
            keyed.append({visibleLength(line), line});
        std::stable_sort(keyed.begin(), keyed.end(), [longest](const auto &a, const auto &b) {
            return longest ? a.first > b.first : a.first < b.first;
        });
        for (int i = 0; i < keyed.size(); ++i)
            lines[i] = keyed.at(i).second;
        break;
    }
    case RemoveDuplicates: {
        QSet<QString> seen;
        seen.reserve(lines.size());
        QStringList kept;
        kept.reserve(lines.size());
        for (const QString &line : std::as_const(lines)) {
            if (seen.contains(line))
                continue;
            seen.insert(line);
            kept.append(line);
        }
        lines = kept;
        break;
    }
    case Reverse:
        std::reverse(lines.begin(), lines.end());
        break;
    default:
        return text;
    }

    QString result = lines.join(QLatin1Char('\n'));
    if (trailingNewline)
        result.append(QLatin1Char('\n'));
    return result;
}

} // namespace LineTools
