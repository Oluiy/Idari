using Billing.Domain.Services;

namespace Billing.Api.Controllers
{
    [ApiController]
    public class InvoiceController
    {
        private readonly InvoiceService _invoices;

        public InvoiceController(InvoiceService invoices) { _invoices = invoices; }

        [HttpPost]
        public decimal Settle(Guid account) { return _invoices.Settle(account); }

        [HttpGet]
        public InvoiceService Preview() { return new InvoiceService(null); }
    }
}
