from fastapi import APIRouter

router = APIRouter(prefix="/api/reports")


@router.get("/{report_id}")
def read_report(report_id: int):
    return {}
