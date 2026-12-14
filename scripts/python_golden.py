"""Regenerate `tests/fixtures/golden/*.json` from the Python reference implementation.

Runs `yfinance_ir` (default: ../yfinance-ir, commit 6e9f039) offline against the same
recorded fixtures the Rust tests replay, and dumps its outputs as JSON. Requires
`pandas numpy jdatetime openpyxl requests responses`:

    python3 -m venv /tmp/yfir-venv
    /tmp/yfir-venv/bin/pip install pandas numpy jdatetime openpyxl requests responses
    /tmp/yfir-venv/bin/python scripts/python_golden.py [path/to/yfinance-ir]
"""

import datetime as dt
import json
import math
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
FIXTURES = os.path.join(ROOT, "tests", "fixtures")
GOLDEN = os.path.join(FIXTURES, "golden")
PYTHON_REF = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "..", "yfinance-ir")
sys.path.insert(0, os.path.abspath(PYTHON_REF))

import pandas as pd  # noqa: E402
import responses  # noqa: E402

from yfinance_ir import _cache, set_config  # noqa: E402
from yfinance_ir.fundamentals import parse_datasource  # noqa: E402
from yfinance_ir.sources import sci, tsetmc  # noqa: E402
from yfinance_ir.ticker import Ticker  # noqa: E402

SCI_WORKBOOK = "ts_national_140505-14050618165053.xlsx"
MONTHS = ["فروردین", "اردیبهشت ", "خرداد", "تیر", "مرداد", "شهریور",
          "مهر", "آبان", "آذر", "دی", "بهمن", "اسفند"]

FOLAD = "46348559193224090"
AHROM = "17914401175772326"
TEDPIX = "32097828799138957"


def fixture(name):
    with open(os.path.join(FIXTURES, name), encoding="utf-8") as handle:
        return json.load(handle) if name.endswith(".json") else handle.read()


def clean(value):
    if value is None:
        return None
    if isinstance(value, float):
        return None if math.isnan(value) else value
    if isinstance(value, (pd.Timestamp, dt.datetime)):
        return value.isoformat()
    if isinstance(value, dt.date):
        return value.isoformat()
    if hasattr(value, "item"):
        return clean(value.item())
    return value


def frame_json(frame):
    return {
        "index": [clean(i) for i in frame.index],
        "columns": {c: [clean(v) for v in frame[c].tolist()] for c in frame.columns},
    }


def dump(name, payload):
    with open(os.path.join(GOLDEN, f"{name}.json"), "w", encoding="utf-8") as handle:
        json.dump(payload, handle, ensure_ascii=False, indent=1, default=clean)
    print("wrote", name)


def mock_json(mock, path, name):
    mock.add(responses.GET, tsetmc.BASE + path, json=fixture(name))


def mock_folad(mock):
    mock_json(mock, "/Instrument/GetInstrumentSearch/فولاد", "tsetmc_search_folad.json")
    mock_json(mock, f"/Instrument/GetInstrumentIdentity/{FOLAD}", "tsetmc_identity_folad.json")
    mock_json(mock, f"/Instrument/GetInstrumentInfo/{FOLAD}", "tsetmc_info_folad.json")
    mock_json(mock, f"/ClosingPrice/GetClosingPriceInfo/{FOLAD}", "tsetmc_closingprice_info_folad.json")
    mock_json(mock, f"/ClosingPrice/GetClosingPriceDailyList/{FOLAD}/0", "tsetmc_daily_folad.json")
    mock_json(mock, f"/ClosingPrice/GetPriceAdjustList/{FOLAD}", "tsetmc_adjust_folad.json")
    mock_json(mock, f"/Instrument/GetInstrumentShareChange/{FOLAD}", "tsetmc_sharechange_folad.json")
    mock_json(mock, f"/BestLimits/{FOLAD}", "tsetmc_bestlimits_folad.json")
    mock_json(mock, f"/ClientType/GetClientType/{FOLAD}/1/0", "tsetmc_clienttype_folad.json")
    mock_json(mock, f"/Shareholder/{FOLAD}/20260920", "tsetmc_shareholders_folad.json")
    mock.add(
        responses.GET,
        f"{tsetmc.OLD_BASE}/tsev2/data/clienttype.aspx?i={FOLAD}",
        body=fixture("tsetmc_clienttype_history_folad.txt"),
        content_type="text/plain",
    )


def mock_ahrom(mock):
    mock_json(mock, "/Instrument/GetInstrumentSearch/اهرم", "tsetmc_search_ahrom.json")
    mock_json(mock, f"/Instrument/GetInstrumentIdentity/{AHROM}", "tsetmc_identity_ahrom.json")
    mock_json(mock, "/Instrument/GetInstrumentOptionMarketWatch/0", "tsetmc_option_watch.json")
    mock_json(mock, f"/Fund/GetETFByInsCode/{AHROM}", "tsetmc_etf_ahrom.json")
    # NAV block and quote reuse folad payloads: only the ETF-specific keys differ
    mock_json(mock, f"/Instrument/GetInstrumentInfo/{AHROM}", "tsetmc_info_folad.json")
    mock_json(mock, f"/ClosingPrice/GetClosingPriceInfo/{AHROM}", "tsetmc_closingprice_info_folad.json")


def mock_tedpix(mock):
    mock.add(responses.GET, tsetmc.BASE + "/Instrument/GetInstrumentSearch/شاخص کل",
             json={"instrumentSearch": []})
    mock_json(mock, "/Index/GetIndexB1LastAll/All/1", "tsetmc_indices_flow1.json")
    mock.add(responses.GET, tsetmc.BASE + "/Index/GetIndexB1LastAll/All/2", json={"indexB1": []})
    mock_json(mock, f"/Index/GetIndexB2History/{TEDPIX}", "tsetmc_index_history_tedpix.json")


def write_sci_workbook(path, levels, title="شاخص قیمت مصرف کننده ... برمبنای سال پایه 100=1400"):
    """Synthetic workbook shaped like SCI's `جدول 1` (same layout as the Python tests)."""
    import openpyxl

    book = openpyxl.Workbook()
    book.remove(book.active)
    book.create_sheet("فهرست")
    sheet = book.create_sheet("جدول 1")
    sheet.cell(row=1, column=1, value=title)
    column = 2
    for year, values in levels.items():
        for offset, (month, value) in enumerate(zip(MONTHS, values)):
            if offset == 0:
                sheet.cell(row=2, column=column, value=year)
            sheet.cell(row=3, column=column, value=month)
            if value is not None:
                sheet.cell(row=4, column=column, value=value)
                sheet.cell(row=5, column=column, value=value * 2)
            column += 1
    for _ in range(2):
        sheet.cell(row=4, column=column, value=None)
        column += 1
    sheet.cell(row=4, column=1, value="شاخص كل")
    sheet.cell(row=5, column=1, value="خوراكی\u200cها")
    book.save(path)


def golden_sci():
    path = os.path.join(FIXTURES, "sci_ts_national.xlsx")
    write_sci_workbook(path, {1403: [100.0] * 12, 1404: [110.0, 121.0] + [None] * 10})
    with open(path, "rb") as handle:
        body = handle.read()
    with responses.RequestsMock(assert_all_requests_are_fired=False) as mock:
        mock.add(responses.GET, sci.PRICES_URL, body=fixture("sci_prices.html"),
                 content_type="text/html")
        mock.add(responses.GET, sci.BASE + "/Portals/0/Statistics/" + SCI_WORKBOOK, body=body,
                 content_type="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
        ticker = Ticker("CPI")
        dump("cpi_history", frame_json(ticker.history(period="max")))
        dump("cpi_info", ticker.info)


def golden_codal():
    for name in ("codal_income_folad", "codal_cashflow_folad"):
        frame = parse_datasource(fixture(f"{name}.json"))
        dump(name, {
            "periods": [c.strftime("%Y-%m-%d") for c in frame.columns],
            "rows": [[label, [clean(v) for v in frame.loc[label].tolist()]] for label in frame.index],
        })


def golden_folad():
    with responses.RequestsMock(assert_all_requests_are_fired=False) as mock:
        mock_folad(mock)
        ticker = Ticker("فولاد")
        info = ticker.info
        dump("folad_info", info)
        dump("folad_orderbook", frame_json(ticker.orderbook))
        dump("folad_client_types", frame_json(ticker.client_types))
        dump("folad_client_type_history", frame_json(ticker.client_type_history()))
        dump("folad_major_holders", frame_json(ticker.major_holders))
        dump("folad_actions", frame_json(ticker.actions))
        dump("folad_history_adjusted", frame_json(
            ticker.history(period="max", auto_adjust=True, actions=True)))
        dump("folad_history_raw", frame_json(
            ticker.history(period="max", auto_adjust=False, actions=True)))


def golden_folad_intraday():
    rows = fixture("tsetmc_trades_folad_20240930.json")["tradeHistory"]
    with responses.RequestsMock(assert_all_requests_are_fired=False) as mock:
        mock_json(mock, "/Instrument/GetInstrumentSearch/فولاد", "tsetmc_search_folad.json")
        mock_json(mock, f"/Instrument/GetInstrumentIdentity/{FOLAD}", "tsetmc_identity_folad.json")
        mock.add(responses.GET, tsetmc.BASE + f"/ClosingPrice/GetClosingPriceDailyList/{FOLAD}/0",
                 json=fixture("tsetmc_intraday_daily_folad.json"))
        mock.add(responses.GET, tsetmc.BASE + f"/ClosingPrice/GetClosingPriceInfo/{FOLAD}",
                 json={"closingPriceInfo": {"dEven": 20240101, "zTotTran": 0}})
        mock.add(responses.GET, tsetmc.BASE + f"/ClosingPrice/GetPriceAdjustList/{FOLAD}",
                 json={"priceAdjust": []})
        mock.add(responses.GET, tsetmc.BASE + f"/Instrument/GetInstrumentShareChange/{FOLAD}",
                 json={"instrumentShareChange": []})
        mock.add(responses.GET, tsetmc.BASE + f"/Trade/GetTradeHistory/{FOLAD}/20240930/false",
                 json={"tradeHistory": rows})
        ticker = Ticker("فولاد")
        for interval in ("1m", "5m", "15m"):
            frame = ticker.history(start="2024-09-30", end="2024-10-01", interval=interval)
            dump(f"folad_intraday_{interval}", frame_json(frame))


def golden_ahrom():
    with responses.RequestsMock(assert_all_requests_are_fired=False) as mock:
        mock_ahrom(mock)
        ticker = Ticker("اهرم")
        expirations = list(ticker.options)
        chain = ticker.option_chain(expirations[-1])
        dump("ahrom_options", {
            "expirations": expirations,
            "calls": frame_json(chain.calls),
            "puts": frame_json(chain.puts),
            "underlying": chain.underlying,
        })
        dump("ahrom_info", ticker.info)


def golden_tedpix():
    with responses.RequestsMock(assert_all_requests_are_fired=False) as mock:
        mock_tedpix(mock)
        ticker = Ticker("شاخص کل")
        dump("tedpix_history", frame_json(ticker.history(period="max")))
        dump("tedpix_info", ticker.info)


def main():
    os.makedirs(GOLDEN, exist_ok=True)
    with tempfile.TemporaryDirectory() as cache:
        set_config(cache_dir=cache, min_interval=0.0, trust_env=False)
        from yfinance_ir import intraday
        intraday.RETRY_DELAY = 0.0
        for step in (golden_codal, golden_folad, golden_folad_intraday, golden_ahrom, golden_tedpix,
                     golden_sci):
            _cache.get_cache().clear()
            step()


if __name__ == "__main__":
    main()
