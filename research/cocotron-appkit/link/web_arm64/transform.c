// SPDX-License-Identifier: Apache-2.0
#include <libxml/parser.h>
#include <libxslt/transform.h>
#include <libxslt/xslt.h>
#include <libxslt/xsltutils.h>
#include <string.h>
#include <unistd.h>
#define MARK(s) write(2, s "\n", sizeof(s))
static const char style[] =
    "<xsl:stylesheet version='1.0' "
    "xmlns:xsl='http://www.w3.org/1999/XSL/Transform'><xsl:output "
    "method='text'/><xsl:template match='/'><xsl:for-each "
    "select='notes/item[@show=&quot;y&quot;]'><xsl:value-of "
    "select='.'/><xsl:text>|</xsl:text></xsl:for-each></xsl:template></"
    "xsl:stylesheet>";
static int test(xsltStylesheetPtr ss, const char *input, const char *want) {
  xmlDocPtr doc = xmlReadMemory(input, strlen(input), 0, 0, XML_PARSE_NONET);
  if (!doc)
    return 1;
  xmlDocPtr result = xsltApplyStylesheet(ss, doc, 0);
  if (!result)
    return 2;
  xmlChar *out = 0;
  int size = 0;
  if (xsltSaveResultToString(&out, &size, result, ss) < 0)
    return 3;
  if (size != strlen(want) || !out || memcmp(out, want, size))
    return 4;
  write(2, out, size);
  write(2, "\n", 1);
  xmlFree(out);
  xmlFreeDoc(result);
  xmlFreeDoc(doc);
  return 0;
}
int main(void) {
  MARK("start");
  xmlDocPtr doc =
      xmlReadMemory(style, sizeof(style) - 1, 0, 0, XML_PARSE_NONET);
  if (!doc)
    return 40;
  MARK("parsed");
  xsltStylesheetPtr ss = xsltParseStylesheetDoc(doc);
  if (!ss)
    return 41;
  MARK("stylesheet");
  int rc = test(ss,
                "<notes><item show='y'>A</item><item>B</item><item "
                "show='y'>C</item></notes>",
                "A|C|");
  if (rc)
    return 42 + rc;
  rc = test(ss, "<notes><item>A</item><item show='y'>B</item></notes>", "B|");
  if (rc)
    return 52 + rc;
  xsltFreeStylesheet(ss);
  MARK("done");
  return 37;
}
