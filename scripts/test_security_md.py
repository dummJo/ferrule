"""Keep reporting instructions consistent with the channels the owner has checked."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXT = (ROOT / "SECURITY.md").read_text(encoding="utf-8")
POLICY = " ".join(re.sub(r"[`*]", "", TEXT).lower().split())


class SecurityPolicy(unittest.TestCase):
    def test_scope_and_private_contact(self):
        self.assertIn("latest commit on main", POLICY)
        self.assertIn("https://github.com/dummJo", TEXT)
        self.assertNotIn("@", TEXT)
        self.assertIn("send reports privately", POLICY)
        self.assertIn("do not post vulnerability details or secrets in public issues", POLICY)

    def test_no_inactive_reporting_channel(self):
        if (ROOT / "docs/BRANDING.md").is_file():  # The owner checked the template, not its copies.
            self.assertIn("private vulnerability reporting is currently not enabled", POLICY)
            self.assertIn("secret scanning is currently not enabled", POLICY)
        self.assertNotRegex(
            POLICY, r"\b(?:private[- ]vulnerability[- ]reporting|security[- ]advisor(?:y|ies))\b"
            r"(?! (?:is|are) currently not enabled\b)",
        )
        self.assertNotRegex(POLICY, r"security/advisories|report a vulnerability|private-vulnerability-reporting")

    def test_no_service_or_payment_promises(self):
        disclaimers = "this template is not a product with an sla. no response time is promised. no bounty is offered."
        self.assertIn(disclaimers, POLICY)
        self.assertNotRegex(
            POLICY.replace(disclaimers, ""),
            r"\b(?:slas?|service[- ]level|bount\w*|rewards?|respond\w*|response\w*|repl(?:y|ies)|"
            r"acknowledg\w*|within|hours?|days?|weeks?|guarantee\w*)\b",
        )

    def test_no_claim_of_preventing_analysis(self):
        self.assertNotRegex(
            POLICY, r"reverse[- ]?engineer|decompil|disassembl|anti[- ]?(?:analysis|debug)|"
            r"(?:prevent|block|stop|resist)\w* (?:\w+ )*analysis|cannot be analy[sz]ed|invisible",
        )


if __name__ == "__main__":
    unittest.main()
